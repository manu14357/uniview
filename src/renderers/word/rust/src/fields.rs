//! Fields: an instruction such as `PAGE`, and the result Word stored for it.

use crate::model::{Content, Field, Link, Links, NumberFormat};
use crate::props::RunProps;
use std::rc::Rc;
use uniview_cfb::text::decode_windows_1252;

#[derive(Clone, Debug)]
pub enum FieldKind {
    /// Worked out when the page is laid out.
    Value(Field),
    Link(u32),
    Checkbox(bool),
    /// Made from the instruction, whatever result was stored: what was chosen
    /// in a list of a form, a formula, a sign.
    Made(Content),
    /// The stored result is shown.
    Stored,
}

#[derive(Clone, Debug)]
struct Open {
    /// Known from elsewhere than the instruction, whose words may be of any language.
    name: Option<&'static str>,
    instruction: String,
    kind: FieldKind,
    /// After the separator: what comes is the result.
    in_result: bool,
    /// The field was put out already.
    done: bool,
    props: Rc<RunProps>,
    checked: Option<bool>,
    chosen: Option<Rc<str>>,
    /// The link that its text belongs to, its own or the one around it.
    link: u32,
}

/// The fields that are open at this point of the text.
#[derive(Clone, Debug, Default)]
pub struct Fields {
    open: Vec<Open>,
}

impl Fields {
    pub fn begin(&mut self) {
        let link = self.link();
        self.open.push(Open {
            name: None,
            instruction: String::new(),
            kind: FieldKind::Stored,
            in_result: false,
            done: false,
            props: Rc::new(RunProps::default()),
            checked: None,
            chosen: None,
            link,
        });
    }

    pub fn props(&mut self, props: Rc<RunProps>) {
        if let Some(field) = self.open.last_mut() {
            field.props = props;
        }
    }

    /// The field that is open is this one, whatever its instruction begins with.
    pub fn name(&mut self, name: &'static str) {
        if let Some(field) = self.open.last_mut() {
            field.name = Some(name);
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
                Some(text) => FieldKind::Made(Content::Text(text)),
                None => kind_of(field.name, &field.instruction, field.checked, links),
            };
            if let FieldKind::Link(link) = field.kind {
                field.link = link;
            }
        }
    }

    /// The link that the text at this point belongs to.
    pub fn link(&self) -> u32 {
        self.open.last().map_or(0, |field| field.link)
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
                FieldKind::Made(_) => return Some(None),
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
                Some(text) => FieldKind::Made(Content::Text(text)),
                None => kind_of(field.name, &field.instruction, field.checked, &mut Links::default()),
            };
        }
        if field.done || self.open.iter().any(|outer| !outer.in_result || matches!(outer.kind, FieldKind::Value(_))) {
            return None;
        }
        Some((field.kind, field.props))
    }
}

fn kind_of(name: Option<&str>, instruction: &str, checked: Option<bool>, links: &mut Links) -> FieldKind {
    let words = split(instruction);
    let Some(first) = words.first() else {
        return checked.map_or(FieldKind::Stored, FieldKind::Checkbox);
    };
    // What comes behind the name may follow it at once, as in `EQ\f(1,2)`.
    let first = first.find('\\').filter(|end| *end > 0).map_or(first.as_str(), |end| &first[..end]);
    let name = name.unwrap_or(first);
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
        // Words to click on, which are part of the instruction.
        "MACROBUTTON" | "GOTOBUTTON" => {
            let mut rest = instruction.trim_start();
            for _ in 0..2 {
                rest = rest.find(char::is_whitespace).map_or("", |end| rest[end..].trim_start());
            }
            FieldKind::Made(Content::Text(rest.trim_end().into()))
        }
        "SYMBOL" => symbol(&words[1..]).map_or(FieldKind::Stored, FieldKind::Made),
        "EQ" => match crate::eq::read(&instruction.trim_start()[first.len()..]) {
            Some(formula) => FieldKind::Made(formula),
            None => FieldKind::Stored,
        },
        "PAGEREF" | "REF" if words.iter().any(|word| word == "\\h") => match words.get(1) {
            Some(place) => FieldKind::Link(links.add(Link::Bookmark(place.as_str().into()))),
            None => FieldKind::Stored,
        },
        _ => FieldKind::Stored,
    }
}

/// `183 \f "Symbol" \s 10`: a sign by its number.
fn symbol(words: &[String]) -> Option<Content> {
    let first = words.first()?;
    let code = match first.strip_prefix("0x").or(first.strip_prefix("0X")) {
        Some(digits) => u32::from_str_radix(digits, 16).ok()?,
        None => first.parse().ok()?,
    };
    let has = |name: &str| words.iter().any(|word| word.eq_ignore_ascii_case(name));
    let font = words.iter().enumerate().find_map(|(i, word)| match word.strip_prefix("\\f") {
        Some("") => words.get(i + 1).cloned(),
        Some(name) => Some(name.trim_matches('"').to_string()),
        None => None,
    });
    let letter = match code {
        // A byte in the letters of Windows, unless the font has signs.
        0x80..=0xFF if !has("\\u") => decode_windows_1252(&[code as u8]).chars().next()?,
        _ => char::from_u32(code)?,
    };
    Some(match font.filter(|font| !has("\\u") && code <= 0xFF && uniview_text::is_symbol_font(font)) {
        Some(font) => Content::Symbol(font.into(), char::from_u32(0xF000 + code)?),
        None => Content::Text(letter.to_string().into()),
    })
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

    /// A field kind that can be compared.
    #[derive(Debug, PartialEq)]
    enum Shown {
        Value(Field),
        Link(u32),
        Made(String),
        Other,
    }

    impl Shown {
        fn of(kind: FieldKind) -> Shown {
            match kind {
                FieldKind::Value(field) => Shown::Value(field),
                FieldKind::Link(link) => Shown::Link(link),
                FieldKind::Made(Content::Text(text)) => Shown::Made(text.to_string()),
                FieldKind::Made(other) => Shown::Made(format!("{other:?}")),
                _ => Shown::Other,
            }
        }
    }

    #[test]
    fn instructions() {
        let mut links = Links::default();
        let mut kind = |text: &str| Shown::of(kind_of(None, text, None, &mut links));
        assert_eq!(kind(" PAGE  \\* ROMAN "), Shown::Value(Field::Page(Some(NumberFormat::UpperRoman))));
        assert_eq!(kind("page \\* MERGEFORMAT"), Shown::Value(Field::Page(None)));
        assert_eq!(kind("HYPERLINK \"http://a.b/c d\""), Shown::Link(1));
        assert_eq!(kind("HYPERLINK \\l \"_Toc1\""), Shown::Link(2));
        assert_eq!(kind("HYPERLINK \"file:///c:/x\""), Shown::Link(0));
        assert_eq!(kind("DATE \\@ \"d MMM\""), Shown::Other);
        assert_eq!(kind(""), Shown::Other);
        assert_eq!(kind("MACROBUTTON NoName [Click here  to type] "), Shown::Made("[Click here  to type]".into()));
        assert_eq!(kind("SYMBOL 183 \\f \"Symbol\" \\s 10"), Shown::Made("Symbol(\"Symbol\", '\\u{f0b7}')".into()));
        assert_eq!(kind("SYMBOL 128 \\f Arial"), Shown::Made("€".into()));
        assert_eq!(kind("SYMBOL 0x41 \\u"), Shown::Made("A".into()));
        assert_eq!(kind("SYMBOL"), Shown::Other);
        assert!(matches!(kind("EQ\\f(1,2)"), Shown::Made(text) if text.contains("Fraction")));
        assert!(matches!(kind_of(Some("PAGE"), "SEITE", None, &mut Links::default()), FieldKind::Value(Field::Page(None))));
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
        assert_eq!(Shown::of(fields.end().unwrap().0), Shown::Value(Field::Pages(None)));
    }
}
