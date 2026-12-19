//! Which shape of the layout and the master a placeholder stands for.

use std::rc::Rc;

use uniview_drawing::shape::{placeholder, Inherited};
use uniview_drawing::text::Look;
use uniview_drawing::TextLevels;
use uniview_opc::Node;

/// The shapes of a slide, of its layout and of its master, and the text
/// styles that go with them.
pub struct Family<'a> {
    pub layout: Option<(Node<'a>, Look<'a>)>,
    pub master: Option<(Node<'a>, Look<'a>)>,
    pub title: Rc<TextLevels>,
    pub body: Rc<TextLevels>,
    pub other: Rc<TextLevels>,
}

/// Types that stand for the same place on the master.
fn on_master(kind: &str) -> &str {
    match kind {
        "title" | "ctrTitle" => "title",
        "dt" | "ftr" | "sldNum" | "hdr" => kind,
        _ => "body",
    }
}

fn kind_of<'a>(ph: Node<'a>) -> &'a str {
    ph.attr("type").unwrap_or("obj")
}

/// All placeholders among `shapes`, also inside groups.
fn find<'a>(shapes: Node<'a>, wanted: &dyn Fn(Node<'a>) -> bool) -> Option<Node<'a>> {
    let mut groups = vec![shapes];
    while let Some(group) = groups.pop() {
        for shape in group.children() {
            if shape.name() == "grpSp" {
                groups.push(shape);
            } else if placeholder(shape).is_some_and(wanted) {
                return Some(shape);
            }
        }
    }
    None
}

impl<'a> Family<'a> {
    pub fn inherit(&self, shape: Node<'a>) -> Option<Inherited<'a>> {
        let ph = placeholder(shape)?;
        let (kind, index) = (kind_of(ph), ph.attr("idx"));
        let in_layout = self.layout.and_then(|(shapes, look)| {
            let by_index = || {
                let index = index?;
                find(shapes, &|other| other.attr("idx") == Some(index) && is_like(kind, kind_of(other)))
            };
            let by_kind = || find(shapes, &|other| kind_of(other) == kind);
            let by_place = || find(shapes, &|other| on_master(kind_of(other)) == on_master(kind) && on_master(kind) != "body");
            Some((by_index().or_else(by_kind).or_else(by_place)?, look))
        });
        // A layout may have made something else of the place.
        let kind = match in_layout.and_then(|(shape, _)| placeholder(shape)) {
            Some(other) if ph.attr("type").is_none() => kind_of(other),
            _ => kind,
        };
        let in_master = self.master.and_then(|(shapes, look)| {
            Some((find(shapes, &|other| on_master(kind_of(other)) == on_master(kind))?, look))
        });
        let base = match on_master(kind) {
            "title" => &self.title,
            "body" => &self.body,
            _ => &self.other,
        };
        let shapes: Vec<_> = in_layout.into_iter().chain(in_master).collect();
        let mut levels = base.clone();
        for (shape, look) in shapes.iter().rev() {
            if let Some(styles) = shape.at("txBody/lstStyle").filter(|styles| styles.children().next().is_some()) {
                Rc::make_mut(&mut levels).apply(styles, look);
            }
        }
        Some(Inherited { shapes, levels })
    }
}

/// Whether placeholders with the same number may be of these types: the number
/// alone is not enough in files where layouts were exchanged.
fn is_like(kind: &str, other: &str) -> bool {
    kind == other || on_master(kind) == on_master(other) || kind == "obj" || other == "obj"
}
