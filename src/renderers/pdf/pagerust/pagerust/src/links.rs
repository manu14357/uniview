//! The links of a page.

use crate::page_transform;
use kurbo::{Affine, Point, Rect};
use pagerust_interpret::pagerust_syntax::Pdf;
use pagerust_interpret::pagerust_syntax::object::{
    Array, Dict, Name, MaybeRef, Object, ObjectIdentifier, Rect as PdfRect, String as PdfString,
};
use pagerust_interpret::pagerust_syntax::text_string;
use pagerust_interpret::util::RectExt;
use rustc_hash::FxHashMap;

/// A part of a page that leads somewhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// Where it is on the page.
    pub area: Rect,
    /// Where it leads.
    pub target: Target,
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// An address, as the file has it.
    Address(String),
    /// A place in the document.
    Page {
        /// The index of the page.
        index: usize,
        /// How far below the top of the page, if the file says so.
        y: Option<f64>,
    },
}

/// Finds the links of the pages of a document and the places they lead to.
#[derive(Default)]
pub struct LinkReader {
    /// The index of every page, by its object.
    pages: FxHashMap<ObjectIdentifier, usize>,
}

/// More links on a page than anybody can click on.
const MAX_LINKS: usize = 10_000;
/// How deep and how wide a tree of names may be.
const MAX_TREE_DEPTH: usize = 32;
const MAX_TREE_NODES: usize = 10_000;

impl LinkReader {
    /// Prepare for the links of a document.
    pub fn new(pdf: &Pdf) -> Self {
        let pages = pdf.pages().iter().enumerate();
        Self {
            pages: pages
                .filter_map(|(index, page)| Some((page.raw().obj_id()?, index)))
                .collect(),
        }
    }

    /// The links of page `index`, with `scale` pixels per point.
    pub fn links(&self, pdf: &Pdf, index: usize, scale: f64) -> Vec<Link> {
        let Some(page) = pdf.pages().get(index) else {
            return vec![];
        };
        let Some(annotations) = page.raw().get::<Array<'_>>(b"Annots") else {
            return vec![];
        };
        let transform = Affine::scale(scale) * page_transform(page);
        annotations
            .filter_iter::<Dict<'_>>()
            .take(MAX_LINKS)
            .filter(|annotation| {
                annotation.get::<Name<'_>>(b"Subtype").as_deref() == Some(b"Link".as_slice())
            })
            .filter_map(|annotation| {
                let area = annotation.get::<PdfRect>(b"Rect")?.to_kurbo();
                let area = transform.transform_rect_bbox(area);
                let target = self.target(pdf, &annotation, index, scale)?;
                (area.is_finite() && area.area() > 0.0).then_some(Link { area, target })
            })
            .collect()
    }

    fn target(
        &self,
        pdf: &Pdf,
        annotation: &Dict<'_>,
        current: usize,
        scale: f64,
    ) -> Option<Target> {
        let Some(action) = annotation.get::<Dict<'_>>(b"A") else {
            return self.destination(pdf, annotation.get::<Object<'_>>(b"Dest")?, scale);
        };
        match action.get::<Name<'_>>(b"S").as_deref()? {
            b"URI" => {
                let address = text_string(action.get::<PdfString<'_>>(b"URI")?.as_bytes());
                let address = address.trim();
                let address = if address.starts_with("www.") {
                    format!("http://{address}")
                } else {
                    address.to_string()
                };
                (!address.is_empty()).then_some(Target::Address(address))
            }
            b"GoTo" => self.destination(pdf, action.get::<Object<'_>>(b"D")?, scale),
            b"Named" => {
                let last = pdf.pages().len().checked_sub(1)?;
                let index = match action.get::<Name<'_>>(b"N").as_deref()? {
                    b"NextPage" => (current + 1).min(last),
                    b"PrevPage" => current.saturating_sub(1),
                    b"FirstPage" => 0,
                    b"LastPage" => last,
                    _ => return None,
                };
                Some(Target::Page { index, y: None })
            }
            _ => None,
        }
    }

    /// Follow a destination: an array, or the name of one.
    fn destination(&self, pdf: &Pdf, destination: Object<'_>, scale: f64) -> Option<Target> {
        let array = match destination {
            Object::Array(array) => array,
            Object::Name(name) => named_destination(pdf, name.as_ref())?,
            Object::String(name) => named_destination(pdf, name.as_bytes())?,
            _ => return None,
        };
        let mut raw = array.raw_iter();
        let page = raw.next()?;
        let index = match page {
            MaybeRef::Ref(page) => {
                *self.pages.get(&page.into())?
            }
            MaybeRef::NotRef(object) => {
                usize::try_from(object.into_i32()?).ok()?
            }
        };
        let page = pdf.pages().get(index)?;
        let mut items = array.iter::<Object<'_>>().skip(1);
        let top = match items.next().and_then(Object::into_name).as_deref() {
            Some(b"XYZ") => items.nth(1),
            Some(b"FitH" | b"FitBH") => items.next(),
            Some(b"FitR") => items.nth(3),
            _ => None,
        };
        let y = top
            .and_then(Object::into_f32)
            .map(|top| (page_transform(page) * Point::new(0.0, f64::from(top))).y * scale)
            .filter(|y| y.is_finite() && *y > 0.0);
        Some(Target::Page { index, y })
    }
}

fn named_destination<'a>(pdf: &'a Pdf, name: &[u8]) -> Option<Array<'a>> {
    let catalog = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id())?;
    let found = catalog
        .get::<Dict<'_>>(b"Dests")
        .and_then(|names| names.get::<Object<'_>>(name))
        .or_else(|| {
            let tree = catalog.get::<Dict<'_>>(b"Names")?.get::<Dict<'_>>(b"Dests")?;
            find_name(&tree, name, 0, &mut 0)
        })?;
    match found {
        Object::Array(array) => Some(array),
        Object::Dict(dict) => dict.get::<Array<'_>>(b"D"),
        _ => None,
    }
}

/// Look a name up in a name tree, skipping the branches that cannot have it.
fn find_name<'a>(
    node: &Dict<'a>,
    name: &[u8],
    depth: usize,
    visited: &mut usize,
) -> Option<Object<'a>> {
    *visited += 1;
    if depth > MAX_TREE_DEPTH || *visited > MAX_TREE_NODES {
        return None;
    }
    if let Some(names) = node.get::<Array<'_>>(b"Names") {
        let mut items = names.iter::<Object<'_>>();
        while let (Some(key), Some(value)) = (items.next(), items.next()) {
            if key.into_string().is_some_and(|key| key.as_bytes() == name) {
                return Some(value);
            }
        }
    }
    let kids = node.get::<Array<'_>>(b"Kids")?;
    kids.filter_iter::<Dict<'_>>()
        .filter(|kid| {
            let Some(limits) = kid.get::<Array<'_>>(b"Limits") else {
                return true;
            };
            let mut limits = limits.iter::<PdfString<'_>>();
            let first = limits.next();
            let last = limits.next();
            first.is_none_or(|first| first.as_bytes() <= name)
                && last.is_none_or(|last| last.as_bytes() >= name)
        })
        .find_map(|kid| find_name(&kid, name, depth + 1, visited))
}
