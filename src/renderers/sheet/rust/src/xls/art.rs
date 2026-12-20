//! Paints the shapes of an `.xls` file into display lists.

use std::rc::Rc;

use uniview_drawing::chart::draw_chart;
use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, draw, Found, Host, Palette, PictureStore, Props, Shape};
use uniview_drawing::media::{PictureFile, PictureSource};
use uniview_drawing::text::{CharStyle, Inline, ParaStyle, Paragraph, Strike, TextAlign, TextBody, Underline};
use uniview_drawing::{Color, ColorMap, Colors, Fill, List, Look, Media, NoHost, PartLinks, Rect, TextLevels, Theme};
use uniview_opc::{Package, Relationships, Tree};
use uniview_text::Fonts;

use super::drawing::{link, OldShape, ShapeText};
use crate::art::{CellFormats, TEXT_SIZE};
use crate::grid::NO_XF;
use crate::style::{Font, Styles};

/// The pictures of a workbook, and what its shapes have in common.
pub struct Art {
    store: PictureStore,
    media: Media,
    /// Charts look for their parts in one; those of old files have none.
    package: Option<Package>,
}

impl Art {
    /// `group` is the record that all sheets share. The properties in it are no
    /// defaults of the shapes: Office wrote there what its next shape would get.
    pub fn new(group: &[u8]) -> Art {
        let content = escher::Record::at(Data(group), 0).map_or(Data(&[]), |record| record.data);
        Art { store: PictureStore::read(content), media: Media::default(), package: Package::open(no_parts()).ok() }
    }

    pub fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        self.media.file(None, number)
    }

    /// The display list of a shape in a box of `size`.
    pub fn draw(&self, shape: &OldShape, size: (f32, f32), styles: &Styles, fonts: &mut Fonts) -> List {
        let mut list = List::new();
        let host = Sheet { art: self, shape, styles, rect: Rect::new(0.0, 0.0, size.0, size.1) };
        let drawing = escher::Drawing::read(Data(&shape.records));
        draw(&mut list, fonts, &drawing.shapes, &host, PictureSource { media: &self.media, package: None });
        list
    }

    /// The display list of a chart that is written as a `chartSpace`.
    pub fn chart(&self, chart: &str, size: (f32, f32), date1904: bool, fonts: &mut Fonts) -> List {
        let mut list = List::new();
        let chart = Tree::parse(chart);
        let (Some(package), Some(root)) = (&self.package, chart.root()) else { return list };
        let (theme, map, rels) = (Theme::default(), ColorMap::default(), Relationships::default());
        let links = PartLinks { package, rels: &rels, media: &self.media };
        let look = Look {
            colors: Colors { theme: &theme, map: &map, placeholder: None },
            links,
            theme_links: links,
            host: &NoHost,
        };
        let levels = TextLevels::plain("Arial", TEXT_SIZE, Color::BLACK);
        draw_chart(&mut list, root, look, (fonts, &CellFormats { date1904 }), &levels, size, true);
        list
    }
}

/// A package with nothing in it but an empty part.
fn no_parts() -> Vec<u8> {
    let mut zip = vec![0; 100];
    let written: [(usize, &[u8]); 11] = [
        // The part, then the list of parts, then the end that says where the list is.
        (0, b"PK\x03\x04"),
        (26, &[1]),
        (30, b"x"),
        (31, b"PK\x01\x02"),
        (59, &[1]),
        (77, b"x"),
        (78, b"PK\x05\x06"),
        (86, &[1]),
        (88, &[1]),
        (90, &[47]),
        (94, &[31]),
    ];
    for (at, bytes) in written {
        zip[at..at + bytes.len()].copy_from_slice(bytes);
    }
    zip
}

/// Excel writes next to the text where it is in its shape; others write it as
/// these two properties. By place from top to bottom, then by direction.
static PLACES: [[[u8; 12]; 4]; 4] = {
    const fn places(down: u8) -> [[u8; 12]; 4] {
        const fn both(down: u8, flow: u8) -> [u8; 12] {
            [0x87, 0, down, 0, 0, 0, 0x88, 0, flow, 0, 0, 0]
        }
        [both(down, 0), both(down, 1), both(down, 2), both(down, 3)]
    }
    [places(0), places(0), places(1), places(2)]
};

/// What the shapes ask about their sheet.
struct Sheet<'a> {
    art: &'a Art,
    shape: &'a OldShape,
    styles: &'a Styles,
    rect: Rect,
}

impl Palette for Sheet<'_> {
    fn scheme(&self, index: u8) -> Color {
        match index {
            0x40 | 0x51 => Color::BLACK,
            0x41 => Color::WHITE,
            0x50 => Color::hex(0xFF_FFE1), // the paper of notes
            _ => Color::hex(self.styles.colors.indexed(index.into()).rgb().unwrap_or(0)),
        }
    }

    fn picture(&self, number: u32) -> Option<Found> {
        self.art.store.picture(number, &[], &self.art.media)
    }
}

impl<'a> Host<'a> for Sheet<'a> {
    fn anchor(&self, _shape: &Shape<'a>) -> Option<Rect> {
        Some(self.rect)
    }

    fn inherited(&self, shape: &Shape<'a>) -> Props<'a> {
        let text = self.shape.objects.get(&shape.id).and_then(|object| object.text.as_ref());
        let place = text.map_or(&PLACES[0][0], |text| &PLACES[usize::from(text.down & 3)][usize::from(text.turned & 3)]);
        let mut props = Props::default();
        props.read(&escher::Record { version: 3, instance: 2, kind: 0xF00B, data: Data(place) });
        props
    }

    fn text(&self, shape: &Shape<'a>) -> Option<TextBody> {
        let text = self.shape.objects.get(&shape.id)?.text.as_ref()?;
        Some(body(text, self.styles))
    }

    fn link(&self, shape: &Shape<'a>) -> Option<Rc<str>> {
        link(shape.props.data(0x382)?.0).map(Into::into)
    }

    fn is_shown(&self, _shape: &Shape<'a>) -> bool {
        true
    }

    fn page(&self) -> (Fill, Rect) {
        (Fill::None, self.rect)
    }
}

fn char_style(font: &Font) -> Rc<CharStyle> {
    Rc::new(CharStyle {
        latin: font.name.clone(),
        size: font.size,
        bold: font.bold,
        italic: font.italic,
        underline: match font.underline {
            0 => Underline::None,
            2 | 4 => Underline::Double,
            _ => Underline::Single,
        },
        strike: if font.strike { Strike::Single } else { Strike::None },
        raise: match font.script {
            1 => 0.3,
            -1 => -0.25,
            _ => 0.0,
        },
        fill: Fill::Solid(Color::hex(font.color.rgb().unwrap_or(0))),
        ..CharStyle::default()
    })
}

/// The text with the fonts that its parts have.
fn body(text: &ShapeText, styles: &Styles) -> TextBody {
    let font = |number: u32| char_style(if number == NO_XF { styles.default_font() } else { styles.font(number) });
    let align = match text.across {
        2 => TextAlign::Center,
        3 => TextAlign::Right,
        4 => TextAlign::Justify,
        7 => TextAlign::Distribute,
        _ => TextAlign::Left,
    };
    let style = Rc::new(ParaStyle { align, ..ParaStyle::default() });
    let mut current = font(text.runs.first().filter(|run| run.start == 0).map_or(NO_XF, |run| run.font));
    let mut runs = text.runs.iter().filter(|run| run.start > 0).peekable();
    let (mut paragraphs, mut at) = (Vec::new(), 0);
    for line in text.text.split('\n') {
        let end = at + line.len();
        let mut pieces = Vec::new();
        while at < end {
            while let Some(run) = runs.next_if(|run| run.start as usize <= at) {
                current = font(run.font);
            }
            let next = runs.peek().map_or(end, |run| (run.start as usize).min(end));
            let piece = text.text.get(at..next).unwrap_or("");
            pieces.push(Inline::Text(piece.trim_end_matches('\r').to_string(), current.clone()));
            at = next;
        }
        at = end + 1;
        paragraphs.push(Paragraph { style: style.clone(), bullet: None, pieces, end: current.clone() });
    }
    TextBody { paragraphs, ..TextBody::default() }
}
