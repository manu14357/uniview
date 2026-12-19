//! Form fields whose value the file has without a drawing of it, and text boxes.

use super::default_appearance::{
    DefaultAppearance, MAX_ITEMS, border_width, color_operator, ellipse, numbers,
};
use crate::context::Context;
use crate::interpret::state::TextStateFont;
use crate::types::BlendMode;
use kurbo::{Affine, Rect};
use pagerust_syntax::object::dict::keys::AS;
use pagerust_syntax::object::{Array, Dict, Name, Object, String as PdfString};
use pagerust_syntax::page::Resources;
use pagerust_syntax::text_string;

const MULTILINE: u32 = 1 << 12;
const PASSWORD: u32 = 1 << 13;
const RADIO: u32 = 1 << 15;
const PUSH_BUTTON: u32 = 1 << 16;
const COMBO: u32 = 1 << 17;
const COMB: u32 = 1 << 24;

/// More characters than this are not for reading.
const MAX_TEXT: usize = 20_000;
/// The space between the border of a field and its text.
const PADDING: f64 = 2.0;
/// From one line to the next, in font sizes.
const LINE_HEIGHT: f64 = 1.15;
/// How far letters such as "g" go below the line, in font sizes.
const DESCENT: f64 = 0.22;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// One line.
    Line,
    /// As many lines as there is room for.
    Lines,
    CheckBox,
    Radio,
}

pub(super) struct Field<'d, 'a> {
    dict: &'d Dict<'a>,
    /// What all fields of the file have in common.
    form: Option<Dict<'a>>,
    kind: Kind,
    /// The width of a field is parted into this many cells, one for each character.
    cells: Option<u32>,
    text: String,
}

impl<'d, 'a> Field<'d, 'a> {
    /// A form field that shows something.
    pub(super) fn new(dict: &'d Dict<'a>, context: &Context<'a>) -> Option<Self> {
        let field_type = inherited(dict, |field| field.get::<Name<'_>>(b"FT"))?;
        let flags = inherited(dict, |field| field.get::<u32>(b"Ff")).unwrap_or(0);
        let value = || inherited(dict, |field| field.get::<Object<'_>>(b"V"));
        let mut cells = None;
        let (kind, text) = match field_type.as_ref() {
            b"Tx" if flags & PASSWORD == 0 => {
                let text = value().as_ref().and_then(string).unwrap_or_default();
                if flags & COMB != 0 {
                    cells = inherited(dict, |field| field.get::<u32>(b"MaxLen"))
                        .filter(|cells| (1..1000).contains(cells));
                }
                let lines = flags & MULTILINE != 0;
                (if lines { Kind::Lines } else { Kind::Line }, text)
            }
            b"Ch" => {
                let chosen: Vec<_> = match value() {
                    Some(Object::Array(values)) => {
                        let values = values.iter::<Object<'_>>().take(MAX_ITEMS);
                        values.filter_map(|value| string(&value)).collect()
                    }
                    value => value.as_ref().and_then(string).into_iter().collect(),
                };
                let shown = chosen
                    .into_iter()
                    .map(|value| option_text(dict, &value).unwrap_or(value));
                if flags & COMBO != 0 {
                    (Kind::Line, shown.take(1).collect())
                } else {
                    (Kind::Lines, shown.collect::<Vec<_>>().join("\n"))
                }
            }
            b"Btn" if flags & PUSH_BUTTON == 0 => {
                let state = dict
                    .get::<Name<'_>>(AS)
                    .or_else(|| value()?.into_name())?;
                if state.as_ref() == b"Off" {
                    return None;
                }
                let radio = flags & RADIO != 0;
                (if radio { Kind::Radio } else { Kind::CheckBox }, String::new())
            }
            _ => return None,
        };
        Some(Self {
            dict,
            form: form(context),
            kind,
            cells,
            text,
        })
    }

    /// A text box that is no form field.
    pub(super) fn text_box(dict: &'d Dict<'a>, context: &Context<'a>) -> Self {
        let text = dict.get::<Object<'_>>(b"Contents");
        Self {
            dict,
            form: form(context),
            kind: Kind::Lines,
            cells: None,
            text: text.as_ref().and_then(string).unwrap_or_default(),
        }
    }

    /// `shown` is the content that the file gives, if any.
    pub(super) fn appearance(
        self,
        rect: Rect,
        shown: Option<&[u8]>,
        context: &mut Context<'a>,
    ) -> Option<DefaultAppearance<'a>> {
        let has_text = !self.text.trim().is_empty();
        if let Some(shown) = shown {
            // A program that fills in a form may leave the drawing to the viewer.
            let outdated = self.form.as_ref()?.get::<bool>(b"NeedAppearances");
            if !has_text || outdated != Some(true) || shows_text(shown) {
                return None;
            }
        }
        let (width, height) = (rect.width(), rect.height());
        if !(0.1..1e5).contains(&width) || !(0.1..1e5).contains(&height) {
            return None;
        }

        // The content is laid out upright from the origin, and then turned into its place.
        let look = self.dict.get::<Dict<'_>>(b"MK");
        let turn = look.as_ref().and_then(|look| look.get::<i32>(b"R"));
        let turn = turn.unwrap_or(0).rem_euclid(360);
        let place = Affine::translate((rect.x0, rect.y0));
        let transform = place
            * match turn {
                90 => Affine::new([0.0, 1.0, -1.0, 0.0, width, 0.0]),
                180 => Affine::new([-1.0, 0.0, 0.0, -1.0, width, height]),
                270 => Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, height]),
                _ => Affine::IDENTITY,
            };
        let (width, height) = if turn == 90 || turn == 270 {
            (height, width)
        } else {
            (width, height)
        };

        let mut content = Vec::new();
        if let Some(look) = look.filter(|_| shown.is_none()) {
            content.extend(self.background(&look, width, height).bytes());
        }
        let resources = self
            .form
            .as_ref()
            .and_then(|form| form.get::<Dict<'_>>(b"DR"))
            .map(Resources::new);
        match self.kind {
            Kind::CheckBox => content.extend(check_mark(width, height).bytes()),
            Kind::Radio => {
                let side = width.min(height) / 2.0;
                let dot = Rect::from_center_size((width / 2.0, height / 2.0), (side, side));
                content.extend(format!("0 g {}f", ellipse(dot)).bytes());
            }
            Kind::Line | Kind::Lines if has_text => {
                content.extend(format!("q 0 0 {width} {height} re W n ").bytes());
                content.extend(self.lines(width, height, resources.as_ref(), context)?);
                content.extend(b" Q");
            }
            Kind::Line | Kind::Lines => {}
        }
        (!content.is_empty()).then_some(DefaultAppearance {
            content,
            transform,
            resources,
            alpha: 1.0,
            blend_mode: BlendMode::Normal,
        })
    }

    fn background(&self, look: &Dict<'_>, width: f64, height: f64) -> String {
        let color = |key: &[u8], stroke| {
            let color = look.get::<Array<'_>>(key)?;
            color_operator(&numbers(&color), stroke)
        };
        let mut content = String::new();
        if let Some(fill) = color(b"BG", false) {
            content += &format!("{fill}0 0 {width} {height} re f ");
        }
        if let Some(stroke) = color(b"BC", true) {
            let line = border_width(self.dict);
            let (edge, width, height) = (line / 2.0, width - line, height - line);
            content += &format!("{stroke}{line} w {edge} {edge} {width} {height} re S ");
        }
        content
    }

    fn lines(
        &self,
        width: f64,
        height: f64,
        resources: Option<&Resources<'a>>,
        context: &mut Context<'a>,
    ) -> Option<Vec<u8>> {
        let style = inherited(self.dict, |field| field.get::<PdfString<'_>>(b"DA"))
            .or_else(|| self.form.as_ref()?.get::<PdfString<'_>>(b"DA"));
        let style = style.map_or_else(Vec::new, |style| style.as_bytes().to_vec());
        let (name, wanted_size) = font_of(&style);
        let font = resources.and_then(|resources| resources.fonts.get::<Dict<'_>>(&name));
        let font = match font {
            Some(font) => context.resolve_font(&font)?,
            None => context.fallback_font()?,
        };
        let measure = |text: &[u8]| advance(&font, text);
        let room = (width - 2.0 * PADDING).max(1.0);

        let (size, lines) = if self.kind == Kind::Lines {
            let lines: Vec<_> = self.text.split(['\r', '\n']).map(encode).collect();
            let wrapped = |size: f64| -> Vec<_> {
                let lines = lines.iter();
                lines.flat_map(|line| wrap(line, room / size, &measure)).collect()
            };
            let mut size = wanted_size.unwrap_or(12.0);
            let mut shown = wrapped(size);
            while wanted_size.is_none()
                && size > 4.0
                && shown.len() as f64 * size * LINE_HEIGHT > height - 2.0 * PADDING
            {
                size -= 1.0;
                shown = wrapped(size);
            }
            (size, shown)
        } else {
            let line = encode(&self.text);
            let size = wanted_size.unwrap_or_else(|| {
                let widest = match self.cells {
                    Some(_) => f64::INFINITY,
                    None => room / measure(&line).max(0.01),
                };
                ((height - 2.0) / 1.25).min(widest).clamp(1.0, 200.0)
            });
            (size, vec![line])
        };

        let align = inherited(self.dict, |field| field.get::<i32>(b"Q"))
            .or_else(|| self.form.as_ref()?.get::<i32>(b"Q"));
        let first = if self.kind == Kind::Lines {
            height - PADDING - size * (LINE_HEIGHT - DESCENT)
        } else {
            (height - size) / 2.0 + size * DESCENT
        };

        let mut content = b"BT ".to_vec();
        content.extend(&style);
        content.extend(b" /");
        content.extend(&name);
        content.extend(format!(" {size} Tf ").bytes());
        for (index, line) in lines.iter().enumerate() {
            let y = first - index as f64 * size * LINE_HEIGHT;
            if y < -size {
                break;
            }
            if let Some(cells) = self.cells {
                let cell = width / f64::from(cells);
                for (column, letter) in line.chunks(1).take(cells as usize).enumerate() {
                    let middle = (column as f64 + 0.5) * cell;
                    show(&mut content, middle - measure(letter) * size / 2.0, y, letter);
                }
                continue;
            }
            let spare = room - measure(line) * size;
            let indent = match align {
                Some(1) => spare / 2.0,
                Some(2) => spare,
                _ => 0.0,
            };
            show(&mut content, PADDING + indent, y, line);
        }
        content.extend(b"ET");
        Some(content)
    }
}

/// What all fields of a file have in common.
fn form<'a>(context: &Context<'a>) -> Option<Dict<'a>> {
    let catalog = context.xref.get::<Dict<'_>>(context.xref.root_id())?;
    catalog.get::<Dict<'_>>(b"AcroForm")
}

/// A field leaves out what it has in common with its siblings: its parent has that.
fn inherited<'a, T>(dict: &Dict<'a>, read: impl Fn(&Dict<'a>) -> Option<T>) -> Option<T> {
    const MAX_DEPTH: usize = 20;
    let mut current = dict.clone();
    for _ in 0..MAX_DEPTH {
        if let Some(value) = read(&current) {
            return Some(value);
        }
        current = current.get::<Dict<'_>>(b"Parent")?;
    }
    None
}

fn string(object: &Object<'_>) -> Option<String> {
    match object {
        Object::String(string) => Some(text_string(string.as_bytes())),
        Object::Name(name) => Some(String::from_utf8_lossy(name.as_ref()).into_owned()),
        Object::Stream(stream) => Some(text_string(&stream.decoded_data().ok()?)),
        Object::Number(number) => Some(number.as_f64().to_string()),
        _ => None,
    }
}

/// What a choice is called when that is not its value.
fn option_text(dict: &Dict<'_>, value: &str) -> Option<String> {
    let options = inherited(dict, |field| field.get::<Array<'_>>(b"Opt"))?;
    options
        .iter::<Array<'_>>()
        .take(MAX_ITEMS)
        .find_map(|pair| {
            let mut pair = pair.iter::<Object<'_>>();
            let found = string(&pair.next()?)? == value;
            let text = string(&pair.next()?)?;
            found.then_some(text)
        })
}

/// Whether some content has an operator that shows text.
fn shows_text(content: &[u8]) -> bool {
    content.windows(2).any(|pair| pair == b"Tj" || pair == b"TJ")
}

/// The name and the size of the font that a default style chooses. Size 0
/// stands for the size that fits.
fn font_of(style: &[u8]) -> (Vec<u8>, Option<f64>) {
    let words: Vec<&[u8]> = style
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    let found = words.windows(3).rev().find(|words| words[2] == b"Tf");
    let Some(&[name, size, _]) = found else {
        return (b"Helv".to_vec(), None);
    };
    let size = std::str::from_utf8(size).ok();
    let size = size.and_then(|size| size.parse::<f64>().ok());
    (
        name.strip_prefix(b"/").unwrap_or(name).to_vec(),
        size.filter(|size| (0.1..1000.0).contains(size)),
    )
}

/// The width of a text in font sizes.
fn advance(font: &TextStateFont<'_>, text: &[u8]) -> f64 {
    let mut width = 0.0;
    let mut at = 0;
    while at < text.len() {
        let code = font.read_code(text, at);
        at += usize::from(code.len.max(1));
        width += font.code_advance(code).x / 1000.0;
    }
    width
}

/// Break a line between words so that no part is wider than `room` font sizes.
fn wrap(line: &[u8], room: f64, measure: &impl Fn(&[u8]) -> f64) -> Vec<Vec<u8>> {
    let mut lines = vec![];
    let mut current: Vec<u8> = vec![];
    let mut width = 0.0;
    for word in line.split_inclusive(|byte| *byte == b' ') {
        if !current.is_empty() && width + measure(word.trim_ascii_end()) > room {
            lines.push(std::mem::take(&mut current));
            width = 0.0;
        }
        current.extend(word);
        width += measure(word);
    }
    lines.push(current);
    lines
}

fn show(content: &mut Vec<u8>, x: f64, y: f64, text: &[u8]) {
    content.extend(format!("1 0 0 1 {x} {y} Tm <").bytes());
    for byte in text {
        content.extend(format!("{byte:02X}").bytes());
    }
    content.extend(b"> Tj ");
}

fn check_mark(width: f64, height: f64) -> String {
    let side = width.min(height);
    let (left, bottom) = ((width - side) / 2.0, (height - side) / 2.0);
    let point = |x: f64, y: f64| format!("{} {}", left + x * side, bottom + y * side);
    format!(
        "0 G {} w 1 j 1 J {} m {} l {} l S",
        side * 0.1,
        point(0.22, 0.5),
        point(0.42, 0.28),
        point(0.78, 0.74)
    )
}

/// The codes of a text in the fonts of forms, which follow Windows' Latin encoding.
fn encode(text: &str) -> Vec<u8> {
    /// The characters of the codes from 0x80 on. Unused codes have a space.
    const SPECIAL: &str = "\u{20ac} \u{201a}\u{192}\u{201e}\u{2026}\u{2020}\u{2021}\u{2c6}\u{2030}\
        \u{160}\u{2039}\u{152} \u{17d}  \u{2018}\u{2019}\u{201c}\u{201d}\u{2022}\u{2013}\u{2014}\
        \u{2dc}\u{2122}\u{161}\u{203a}\u{153} \u{17e}\u{178}";
    text.chars()
        .take(MAX_TEXT)
        .filter_map(|c| match c {
            '\t' => Some(b' '),
            ' '..='~' | '\u{a0}'..='\u{ff}' => u8::try_from(u32::from(c)).ok(),
            _ => {
                let index = SPECIAL.chars().position(|special| special == c)?;
                u8::try_from(0x80 + index).ok()
            }
        })
        .collect()
}
