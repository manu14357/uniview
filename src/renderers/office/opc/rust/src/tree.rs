//! An XML part as a tree in three flat lists, for parts that are looked at more
//! than once or out of order, such as a theme, a chart or a slide master.
//!
//! A tree owns its text, so it can be kept next to the package. Very large
//! parts (sheets, document bodies) are better read once with
//! [`Reader`](crate::xml::Reader).

use std::borrow::Cow;

use crate::xml::{parse_flag, parse_int, parse_num, Event, Ns, Reader, UNDERSTOOD};

/// A piece of [`Tree::text`].
#[derive(Clone, Copy, Debug, Default)]
struct Piece {
    start: u32,
    end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Belongs {
    /// No prefix, or that of the element.
    Element,
    Relationships,
    Other,
}

#[derive(Clone, Debug)]
struct Attribute {
    name: Piece,
    value: Piece,
    belongs: Belongs,
}

#[derive(Clone, Debug)]
struct Element {
    ns: Ns,
    name: Piece,
    text: Piece,
    attributes: (u32, u32),
    /// Positions in the list of elements; 0, the root, stands for none.
    first_child: u32,
    next: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// The document, and behind it the values that had entities in them.
    text: String,
    elements: Vec<Element>,
    attributes: Vec<Attribute>,
}

struct Builder<'a> {
    source: &'a str,
    extra: String,
}

impl Builder<'_> {
    fn piece(&mut self, text: Cow<str>) -> Piece {
        // What was not unescaped is a slice of the source.
        let within = match &text {
            Cow::Borrowed(text) => (text.as_ptr() as usize).checked_sub(self.source.as_ptr() as usize),
            Cow::Owned(_) => None,
        };
        let start = match within {
            Some(start) if start + text.len() <= self.source.len() => start,
            _ => {
                self.extra.push_str(&text);
                self.source.len() + self.extra.len() - text.len()
            }
        };
        Piece { start: start as u32, end: (start + text.len()) as u32 }
    }
}

impl Tree {
    pub fn parse(text: impl Into<String>) -> Self {
        Self::parse_with(text, UNDERSTOOD)
    }

    /// Like [`Tree::parse`], taking the `mc:Choice` branches of `understood`.
    pub fn parse_with(text: impl Into<String>, understood: &[Ns]) -> Self {
        let mut text = text.into();
        let (mut elements, mut attributes) = (Vec::<Element>::new(), Vec::new());
        if u32::try_from(text.len().saturating_mul(2)).is_err() {
            return Self::default(); // no part that is read this way is so large
        }
        let mut build = Builder { source: &text, extra: String::new() };
        let mut reader = Reader::new(&text).understand(understood);
        // The open elements with their last child so far.
        let mut open: Vec<(u32, u32)> = Vec::new();
        while let Some(event) = reader.next_event() {
            match event {
                Event::Start(start) => {
                    let at = elements.len() as u32;
                    if let Some((parent, last)) = open.last_mut() {
                        match *last {
                            0 => elements[*parent as usize].first_child = at,
                            last => elements[last as usize].next = at,
                        }
                        *last = at;
                    } else if at > 0 {
                        break; // a second root
                    }
                    let first = attributes.len() as u32;
                    for attr in start.attrs() {
                        let belongs = match () {
                            _ if attr.is_rel(&start) => Belongs::Relationships,
                            _ if attr.is_of(&start) => Belongs::Element,
                            _ => Belongs::Other,
                        };
                        let name = build.piece(Cow::Borrowed(attr.name));
                        attributes.push(Attribute { name, value: build.piece(attr.value()), belongs });
                    }
                    elements.push(Element {
                        ns: start.ns,
                        name: build.piece(Cow::Borrowed(start.name)),
                        text: Piece::default(),
                        attributes: (first, attributes.len() as u32),
                        first_child: 0,
                        next: 0,
                    });
                    open.push((at, 0));
                }
                Event::End { .. } => drop(open.pop()),
                Event::Text(text) => {
                    let Some(element) = open.last().and_then(|(at, _)| elements.get_mut(*at as usize)) else { continue };
                    let before = element.text;
                    if before.start == before.end {
                        element.text = build.piece(text);
                    } else if !text.trim().is_empty() {
                        let before = match (before.start as usize).checked_sub(build.source.len()) {
                            Some(start) => build.extra[start..before.end as usize - build.source.len()].to_string(),
                            None => build.source[before.start as usize..before.end as usize].to_string(),
                        };
                        element.text = build.piece(Cow::Owned(before + &text));
                    }
                }
            }
        }
        let extra = build.extra;
        text.push_str(&extra);
        Self { text, elements, attributes }
    }

    /// The outermost element; `None` if there is none.
    pub fn root(&self) -> Option<Node<'_>> {
        self.node(0)
    }

    /// The element with this [`Node::id`].
    pub fn node(&self, id: u32) -> Option<Node<'_>> {
        self.elements.get(id as usize).map(|element| Node { tree: self, element, id })
    }

    fn piece(&self, piece: Piece) -> &str {
        self.text.get(piece.start as usize..piece.end as usize).unwrap_or("")
    }
}

/// An element of a [`Tree`].
#[derive(Clone, Copy)]
pub struct Node<'t> {
    tree: &'t Tree,
    element: &'t Element,
    id: u32,
}

impl<'t> Node<'t> {
    /// A number to find this element again with [`Tree::node`].
    pub fn id(self) -> u32 {
        self.id
    }

    pub fn ns(self) -> Ns {
        self.element.ns
    }

    /// Name without prefix.
    pub fn name(self) -> &'t str {
        self.tree.piece(self.element.name)
    }

    pub fn is(self, ns: Ns, name: &str) -> bool {
        self.element.ns == ns && self.name() == name
    }

    fn find(self, name: &str, belongs: impl Fn(Belongs) -> bool) -> Option<&'t str> {
        let (first, end) = self.element.attributes;
        let attributes = self.tree.attributes.get(first as usize..end as usize)?;
        let found = attributes.iter().find(|a| belongs(a.belongs) && self.tree.piece(a.name) == name)?;
        Some(self.tree.piece(found.value))
    }

    /// An attribute without a prefix or with the prefix of its element.
    pub fn attr(self, name: &str) -> Option<&'t str> {
        self.find(name, |belongs| belongs == Belongs::Element)
    }

    /// An attribute of the relationships namespace: `rel("embed")`.
    pub fn rel(self, name: &str) -> Option<&'t str> {
        self.find(name, |belongs| belongs == Belongs::Relationships)
    }

    /// An attribute whatever its prefix.
    pub fn attr_any(self, name: &str) -> Option<&'t str> {
        self.find(name, |_| true)
    }

    /// All attributes as name (without prefix) and value.
    pub fn attrs(self) -> impl Iterator<Item = (&'t str, &'t str)> {
        let (first, end) = self.element.attributes;
        let attributes = self.tree.attributes.get(first as usize..end as usize).unwrap_or(&[]);
        attributes.iter().map(move |a| (self.tree.piece(a.name), self.tree.piece(a.value)))
    }

    pub fn int(self, name: &str) -> Option<i64> {
        parse_int(self.attr(name)?)
    }

    pub fn num(self, name: &str) -> Option<f64> {
        parse_num(self.attr(name)?)
    }

    /// An `ST_OnOff` value.
    pub fn flag(self, name: &str) -> Option<bool> {
        parse_flag(self.attr(name)?)
    }

    /// The text directly in this element.
    pub fn text(self) -> &'t str {
        self.tree.piece(self.element.text)
    }

    pub fn children(self) -> Children<'t> {
        Children { tree: self.tree, next: self.element.first_child }
    }

    /// The first child with this name, whatever its namespace.
    pub fn child(self, name: &str) -> Option<Node<'t>> {
        self.children().find(|child| child.name() == name)
    }

    /// All children with this name.
    pub fn all<'n>(self, name: &'n str) -> impl Iterator<Item = Node<'t>> + use<'t, 'n> {
        self.children().filter(move |child| child.name() == name)
    }

    /// The first element along a path of names: `at("spPr/xfrm/off")`.
    pub fn at(self, path: &str) -> Option<Node<'t>> {
        path.split('/').try_fold(self, |node, name| node.child(name))
    }

    /// This element and all inside it, in the order of the document.
    pub fn descendants(self) -> impl Iterator<Item = Node<'t>> {
        let mut waiting = vec![self];
        std::iter::from_fn(move || {
            let node = waiting.pop()?;
            let from = waiting.len();
            waiting.extend(node.children());
            waiting[from..].reverse();
            Some(node)
        })
    }
}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{}", self.name())?;
        for (name, value) in self.attrs() {
            write!(f, " {name}={value:?}")?;
        }
        write!(f, ">")
    }
}

/// See [`Node::children`].
#[derive(Clone)]
pub struct Children<'t> {
    tree: &'t Tree,
    next: u32,
}

impl<'t> Iterator for Children<'t> {
    type Item = Node<'t>;

    fn next(&mut self) -> Option<Node<'t>> {
        if self.next == 0 {
            return None;
        }
        let node = self.tree.node(self.next)?;
        self.next = node.element.next;
        Some(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_elements_attributes_and_text() {
        let tree = Tree::parse(
            "<r xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' n='a&amp;b'>\n\
             <x r:id='rId1' id='5'><y on='1'>one</y></x><t>a&lt;<!-- -->b</t><x id='6'/></r>",
        );
        let root = tree.root().unwrap();
        assert_eq!((root.name(), root.attr("n")), ("r", Some("a&b")));
        assert_eq!(root.children().count(), 3);
        let x = root.child("x").unwrap();
        assert_eq!((x.rel("id"), x.int("id")), (Some("rId1"), Some(5)));
        assert_eq!(root.at("x/y").unwrap().text(), "one");
        assert_eq!(root.at("x/y").unwrap().flag("on"), Some(true));
        assert_eq!(root.child("t").unwrap().text(), "a<b");
        assert_eq!(root.all("x").filter_map(|x| x.int("id")).collect::<Vec<_>>(), [5, 6]);
        assert!(root.at("x/z").is_none() && root.child("y").is_none());
        let names: Vec<_> = root.descendants().map(Node::name).collect();
        assert_eq!(names, ["r", "x", "y", "t", "x"]);
        assert_eq!(tree.node(x.id()).unwrap().name(), "x");
    }

    #[test]
    fn broken_documents_give_what_there_is() {
        assert!(Tree::parse("").root().is_none());
        assert!(Tree::parse("no xml").root().is_none());
        let tree = Tree::parse("<a><b k='1'><c>text");
        assert_eq!(tree.root().unwrap().at("b/c").unwrap().text(), "text");
        assert_eq!(Tree::parse("<a/><b/>").elements.len(), 1);
    }

    #[test]
    fn survives_damage() {
        let text = "<a x='1&amp;2'>é<b>t&lt;u<!-- c -->v</b><c r:id='9'/></a>";
        let mut random = crate::testing::Random(3);
        for _ in 0..20_000 {
            let damaged = String::from_utf8_lossy(&random.damaged(text.as_bytes())).into_owned();
            let tree = Tree::parse(damaged);
            for node in tree.root().iter().flat_map(|root| root.descendants()) {
                let _ = (node.text(), node.attrs().count());
            }
        }
    }
}
