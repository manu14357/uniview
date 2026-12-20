//! Fields: an instruction such as `PAGE`, and the result Word stored for it.

use crate::model::{Field, Link, Links, NumberFormat};
use crate::props::RunProps;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    /// Worked out when the page is laid out.
    Value(Field),
    Link(u32),
    Checkbox(bool),
    /// What was chosen in a list of a form.
    Choice(Rc<str>),
    /// The stored result is shown.
    Stored,
}

#[derive(Clone, Debug)]
struct Open {
    instruction: String,
    kind: FieldKind,
    /// After the separator: what comes is the result.
    in_result: bool,
    /// The field was put out already.
    done: bool,
    props: Rc<RunProps>,
    checked: Option<bool>,
    chosen: Option<Rc<str>>,
}

/// The fields that are open at this point of the text.
#[derive(Clone, Debug, Default)]
pub struct Fields {
    open: Vec<Open>,
}

impl Fields {
    pub fn begin(&mut self) {
        self.open.push(Open {
            instruction: String::new(),
            kind: FieldKind::Stored,
            in_result: false,
            done: false,
            props: Rc::new(RunProps::default()),
            checked: None,
            chosen: None,
        });
    }

    pub fn props(&mut self, props: Rc<RunProps>) {
        if let Some(field) = self.open.last_mut() {
            field.props = props;
        }
    }

    pub fn instruction(&mut self, text: &str) {
        if let Some(field) = self.open.last_mut().filter(|field| !field.in_result && field.instruction.len() < 100_000) {
            field.instruction.push_str(text);
        }
    }

    /// Whether the box of a form is checked.
    pub fn checked(&mut self, checked: bool) {
        if let Some(field) = self.open.last_mut() {
            field.checked = Some(checked);
        }
    }

    /// What is chosen in the list of a form.
    pub fn chosen(&mut self, text: String) {
        if let Some(field) = self.open.last_mut() {
            field.chosen = Some(text.into());
        }
    }

    pub fn separate(&mut self, links: &mut Links) {
        if let Some(field) = self.open.last_mut() {
            field.in_result = true;
            field.kind = match field.chosen.take() {
                Some(text) => FieldKind::Choice(text),
                None => kind_of(&field.instruction, field.checked, links),
            };
        }
    }

    /// The link that the text at this point belongs to.
    pub fn link(&self) -> u32 {
        let link = |field: &Open| match field.kind {
            FieldKind::Link(link) if field.in_result => Some(link),
            _ => None,
        };
        self.open.iter().rev().find_map(link).unwrap_or(0)
    }

    /// What to do with a piece of text: `None`: show it. `Some(None)`: leave it
    /// out. `Some(field)`: put out this field instead.
    #[allow(clippy::type_complexity)]
    pub fn result(&mut self, props: &Rc<RunProps>) -> Option<Option<(Field, Rc<RunProps>)>> {
        for field in &mut self.open {
            match &field.kind {
                // Inside an instruction nothing shows.
                _ if !field.in_result => return Some(None),
                FieldKind::Value(_) if field.done => return Some(None),
                FieldKind::Choice(_) => return Some(None),
                FieldKind::Value(value) => {
                    field.done = true;
                    return Some(Some((value.clone(), props.clone())));
                }
                _ => {}
            }
        }
        None
    }

    /// The field ends. Gives what was not put out yet.
    pub fn end(&mut self) -> Option<(FieldKind, Rc<RunProps>)> {
        let mut field = self.open.pop()?;
        if !field.in_result {
            field.kind = match field.chosen.take() {
                Some(text) => FieldKind::Choice(text),
                None => kind_of(&field.instruction, field.checked, &mut Links::default()),
            };
        }
        if field.done || self.open.iter().any(|outer| !outer.in_result || matches!(outer.kind, FieldKind::Value(_))) {
            return None;
        }
        Some((field.kind, field.props))
    }
}

fn kind_of(instruction: &str, checked: Option<bool>, links: &mut Links) -> FieldKind {
    let words = split(instruction);
    let Some(name) = words.first() else {
        return checked.map_or(FieldKind::Stored, FieldKind::Checkbox);
    };
    let format = || words.windows(2).find(|w| w[0] == "\\*").and_then(|w| number_format(&w[1]));
    match &*name.to_ascii_uppercase() {
        "PAGE" => FieldKind::Value(Field::Page(format())),
        "NUMPAGES" => FieldKind::Value(Field::Pages(format())),
        "SECTIONPAGES" => FieldKind::Value(Field::SectionPages(format())),
        "FORMCHECKBOX" => FieldKind::Checkbox(checked.unwrap_or(false)),
        "HYPERLINK" => {
            let place = words.windows(2).find(|w| w[0] == "\\l").map(|w| w[1].as_str());
            let address = words.get(1).filter(|word| !word.starts_with('\\'));
            let link = match (address, place) {
                (Some(address), Some(place)) => Link::Address(format!("{address}#{place}").into()),
                (Some(address), None) => Link::Address(address.as_str().into()),
                (None, Some(place)) => Link::Bookmark(place.into()),
                _ => return FieldKind::Stored,
            };
            FieldKind::Link(links.add(link))
        }
        "PAGEREF" | "REF" if words.iter().any(|word| word == "\\h") => match words.get(1) {
            Some(place) => FieldKind::Link(links.add(Link::Bookmark(place.as_str().into()))),
            None => FieldKind::Stored,
        },
        _ => FieldKind::Stored,
    }
}

fn number_format(name: &str) -> Option<NumberFormat> {
    Some(match name {
        "Arabic" | "arabic" => NumberFormat::Decimal,
        "ROMAN" => NumberFormat::UpperRoman,
        "roman" | "Roman" => NumberFormat::LowerRoman,
        "ALPHABETIC" => NumberFormat::UpperLetter,
        "alphabetic" | "Alphabetic" => NumberFormat::LowerLetter,
        "ArabicDash" => NumberFormat::NumberInDash,
        "Ordinal" => NumberFormat::Ordinal,
        "CardText" => NumberFormat::CardinalText,
        "OrdText" => NumberFormat::OrdinalText,
        _ => return None,
    })
}

/// The words of an instruction; quotes hold words together.
fn split(instruction: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = instruction.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '“' | '”' => {
                if quoted {
                    words.push(std::mem::take(&mut word));
                }
                quoted = !quoted;
            }
            '\\' if quoted && matches!(chars.peek(), Some('\\' | '"')) => word.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions() {
        let mut links = Links::default();
        let mut kind = |text: &str| kind_of(text, None, &mut links);
        assert_eq!(kind(" PAGE  \\* ROMAN "), FieldKind::Value(Field::Page(Some(NumberFormat::UpperRoman))));
        assert_eq!(kind("page \\* MERGEFORMAT"), FieldKind::Value(Field::Page(None)));
        assert_eq!(kind("HYPERLINK \"http://a.b/c d\""), FieldKind::Link(1));
        assert_eq!(kind("HYPERLINK \\l \"_Toc1\""), FieldKind::Link(2));
        assert_eq!(kind("HYPERLINK \"file:///c:/x\""), FieldKind::Link(0));
        assert_eq!(kind("DATE \\@ \"d MMM\""), FieldKind::Stored);
        assert_eq!(kind(""), FieldKind::Stored);
        assert_eq!(links.all[1], Link::Bookmark("_Toc1".into()));
    }

    #[test]
    fn a_page_number_replaces_its_stored_result_once() {
        let (mut fields, mut links, props) = (Fields::default(), Links::default(), Rc::new(RunProps::default()));
        assert_eq!(fields.result(&props), None);
        fields.begin();
        fields.instruction("PAGE");
        assert_eq!(fields.result(&props), Some(None));
        fields.separate(&mut links);
        assert_eq!(fields.result(&props).unwrap().unwrap().0, Field::Page(None));
        assert_eq!(fields.result(&props), Some(None));
        assert!(fields.end().is_none());
        // Without a stored result it comes at the end.
        fields.begin();
        fields.instruction("NUMPAGES");
        assert_eq!(fields.end().unwrap().0, FieldKind::Value(Field::Pages(None)));
    }
}
