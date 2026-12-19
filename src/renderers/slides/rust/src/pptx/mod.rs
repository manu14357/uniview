//! `.pptx` and its relatives: OOXML presentations.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use uniview_drawing::media::{Media, PictureFile};
use uniview_drawing::{List, Theme, EMU};
use uniview_opc::{Node, Package, Relationships, Tree};
use uniview_text::Fonts;

use crate::deck::{tidy, Info};

mod inherit;
mod slide;

/// A part with what it refers to.
pub(crate) struct Part {
    pub name: String,
    pub tree: Tree,
    pub rels: Relationships,
}

impl Part {
    /// `p:spTree`, the shapes.
    pub fn shapes(&self) -> Option<Node<'_>> {
        self.tree.root()?.at("cSld/spTree")
    }

    fn related(&self, kind: &str) -> Option<&str> {
        self.rels.first(kind).and_then(|rel| rel.part())
    }
}

/// What a slide looks like without its own shapes: the ones of its layout and
/// master, drawn once for all slides that have them.
type Backdrop = Rc<List>;

pub struct Pptx {
    package: Package,
    media: Media,
    presentation: Part,
    /// The names of the parts of the slides, in their order.
    slides: Vec<String>,
    numbers: HashMap<String, u32>,
    width: f32,
    height: f32,
    first_number: i64,
    table_styles: Option<Tree>,
    /// Masters and layouts, and themes: most slides share them.
    parts: RefCell<HashMap<String, Rc<Part>>>,
    themes: RefCell<HashMap<String, Rc<ThemePart>>>,
    backdrops: RefCell<HashMap<String, Backdrop>>,
}

/// A theme with what its pictures refer to.
type ThemePart = (Theme, Relationships);

/// More slides than this are not shown: the file is broken or a trap.
const MOST_SLIDES: usize = 20_000;

impl Pptx {
    pub fn open(package: Package) -> Result<Self, String> {
        const DAMAGED: &str = "[damaged] This presentation is damaged: its main part is missing. Try to get a fresh copy of it.";
        let name = package.main_part().ok_or(DAMAGED)?;
        let tree = package.tree(&name).ok_or(DAMAGED)?;
        let rels = package.rels(&name);
        let presentation = Part { name, tree, rels };
        let root = presentation.tree.root().ok_or(DAMAGED)?;

        let listed = root.child("sldIdLst").into_iter().flat_map(|list| list.all("sldId"));
        let mut slides: Vec<String> =
            listed.filter_map(|slide| presentation.rels.part(slide.rel("id")?)).map(str::to_string).take(MOST_SLIDES).collect();
        if slides.is_empty() {
            slides = slides_by_name(&package);
        }
        slides.retain(|part| package.contains(part));
        if slides.is_empty() {
            return Err("[empty] This presentation has no slides.".into());
        }
        let numbers = slides.iter().enumerate().map(|(i, part)| (part.clone(), i as u32)).collect();

        let size = root.child("sldSz");
        let side = |name, usual: f64| {
            let value = size.and_then(|size| size.num(name)).unwrap_or(0.0) / EMU;
            if (1.0..=20_000.0).contains(&value) { value as f32 } else { usual as f32 }
        };
        let (width, height) = (side("cx", 960.0), side("cy", 720.0));
        let first_number = root.int("firstSlideNum").unwrap_or(1);
        let table_styles = presentation.related("tableStyles").and_then(|part| package.tree(part));
        Ok(Self {
            media: Media::default(),
            slides,
            numbers,
            width,
            height,
            first_number,
            table_styles,
            parts: RefCell::default(),
            themes: RefCell::default(),
            backdrops: RefCell::default(),
            presentation,
            package,
        })
    }

    pub fn info(&self) -> Info {
        let properties = self.package.properties();
        Info {
            slides: self.slides.len(),
            width: self.width,
            height: self.height,
            title: tidy(properties.title.as_deref().unwrap_or("")),
            author: tidy(properties.author.as_deref().unwrap_or("")),
        }
    }

    pub fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.media.file(Some(&self.package), number)
    }

    pub fn slide(&self, index: usize, fonts: &mut Fonts) -> List {
        let part = self.slides.get(index).and_then(|name| self.read(name));
        part.map(|part| slide::draw(self, &part, index, fonts)).unwrap_or_default()
    }

    /// The text of the notes, without the number and the date on their page.
    pub fn notes(&self, index: usize) -> String {
        let Some(slide) = self.slides.get(index) else { return String::new() };
        let rels = self.package.rels(slide);
        let notes = rels.first("notesSlide").and_then(|rel| rel.part()).and_then(|part| self.read(part));
        let Some(shapes) = notes.as_ref().and_then(|notes| notes.shapes()) else { return String::new() };
        let bodies = shapes.all("sp").filter(|shape| {
            shape.at("nvSpPr/nvPr/ph").is_some_and(|ph| ph.attr("type") == Some("body"))
        });
        let mut text = String::new();
        for paragraph in bodies.filter_map(|shape| shape.child("txBody")).flat_map(|body| body.all("p")) {
            for piece in paragraph.children() {
                match piece.name() {
                    "r" | "fld" => text.push_str(piece.child("t").map_or("", |t| t.text())),
                    "br" => text.push('\n'),
                    _ => {}
                }
            }
            text.push('\n');
        }
        text.trim().to_string()
    }

    fn read(&self, name: &str) -> Option<Part> {
        Some(Part { name: name.to_string(), tree: self.package.tree(name)?, rels: self.package.rels(name) })
    }

    /// A layout or master; read once.
    fn shared(&self, name: &str) -> Option<Rc<Part>> {
        if let Some(part) = self.parts.borrow().get(name) {
            return Some(part.clone());
        }
        let part = Rc::new(self.read(name)?);
        self.parts.borrow_mut().insert(name.to_string(), part.clone());
        Some(part)
    }

    /// The theme `part` refers to, or the one of the presentation.
    fn theme(&self, part: Option<&Part>) -> Rc<ThemePart> {
        let own = part.and_then(|part| part.related("theme"));
        let name = own.or_else(|| self.presentation.related("theme")).unwrap_or("");
        if let Some(theme) = self.themes.borrow().get(name) {
            return theme.clone();
        }
        let theme = self.package.tree(name).map(Theme::new).unwrap_or_default();
        let theme = Rc::new((theme, self.package.rels(name)));
        self.themes.borrow_mut().insert(name.to_string(), theme.clone());
        theme
    }
}

/// The slides of a file that has lost its list of them, by their numbers.
fn slides_by_name(package: &Package) -> Vec<String> {
    let number = |name: &str| name.strip_suffix(".xml")?.rsplit_once("/slides/slide")?.1.parse::<u32>().ok();
    let mut found: Vec<(u32, String)> = package.names().filter_map(|name| Some((number(name)?, name.to_string()))).collect();
    found.sort();
    found.truncate(MOST_SLIDES);
    found.into_iter().map(|(_, name)| name).collect()
}
