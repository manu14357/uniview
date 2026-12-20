//! What is inside of a cell: paragraphs of text, notes and pictures.

use uniview_opc::xml::{Event, Reader, Start};

use super::places::length;

/// A picture that lies over the sheet; its place is counted from the cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub image: String,
    pub alt: String,
    /// Left, top, width and height in pixels.
    pub place: [f64; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub author: String,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Content {
    pub text: String,
    /// From which byte on a text style is used; `None` for that of the cell.
    pub styles: Vec<(usize, Option<String>)>,
    pub link: Option<String>,
    pub note: Option<Note>,
    pub frames: Vec<Frame>,
}

/// Collects text as OpenDocument means it: white space in a row counts once.
#[derive(Default)]
struct Writer {
    text: String,
    paragraphs: u32,
    after_space: bool,
}

impl Writer {
    fn paragraph(&mut self) {
        if self.paragraphs > 0 {
            self.text.push('\n');
        }
        self.paragraphs += 1;
        self.after_space = true;
    }

    fn push(&mut self, text: &str) {
        if self.paragraphs == 0 {
            return;
        }
        for c in text.chars() {
            let space = matches!(c, ' ' | '\t' | '\n' | '\r');
            if !space {
                self.text.push(c);
            } else if !self.after_space {
                self.text.push(' ');
            }
            self.after_space = space;
        }
    }

    /// The elements that stand for characters. False for any other.
    fn special(&mut self, tag: &Start) -> bool {
        match tag.name {
            "p" | "h" => self.paragraph(),
            "s" => {
                let count = tag.attr_any("c").and_then(|text| text.parse::<usize>().ok()).unwrap_or(1);
                self.text.push_str(&" ".repeat(count.min(1000)));
            }
            "tab" => self.text.push('\t'),
            "line-break" => self.text.push('\n'),
            _ => return false,
        }
        self.after_space = matches!(tag.name, "p" | "h");
        true
    }
}

/// Read an element with everything in it: a cell, or the shapes of a sheet.
pub fn read(element: &str) -> Content {
    let mut reader = Reader::new(element);
    let mut content = Content::default();
    let mut writer = Writer::default();
    let mut styles: Vec<String> = Vec::new();
    let mut frame = Frame::default();
    reader.root();
    while let Some(event) = reader.next_event() {
        match event {
            Event::Text(text) => writer.push(&text),
            Event::End { name: "span", .. } => {
                styles.pop();
                content.styles.push((writer.text.len(), styles.last().cloned()));
            }
            // White space between paragraphs is only there to be looked at.
            Event::End { name: "p" | "h", .. } => writer.after_space = true,
            Event::End { .. } => {}
            Event::Start(tag) if writer.special(&tag) => {}
            Event::Start(tag) => match tag.name {
                "span" => {
                    styles.push(tag.attr_any("style-name").unwrap_or_default().into_owned());
                    content.styles.push((writer.text.len(), styles.last().cloned()));
                }
                "a" => content.link = tag.attr_any("href").map(|href| href.into_owned()),
                "annotation" => content.note = Some(note(&mut reader)),
                "frame" => {
                    let size = |name: &str| tag.attr_any(name).and_then(|text| length(&text)).unwrap_or(0.0);
                    frame = Frame { place: [size("x"), size("y"), size("width"), size("height")], ..Frame::default() };
                    frame.alt = tag.attr_any("name").unwrap_or_default().into_owned();
                }
                "image" => {
                    let image = tag.attr_any("href").unwrap_or_default();
                    let inside = !image.contains(':') && !image.starts_with(['/', '\\']) && !image.contains("..");
                    if inside && frame.place[2] > 0.0 && frame.place[3] > 0.0 {
                        content.frames.push(Frame { image: image.trim_start_matches("./").to_string(), ..frame.clone() });
                        frame = Frame::default(); // other forms of the same picture may follow
                    }
                    reader.skip();
                }
                "object" | "object-ole" | "text-box" | "custom-shape" | "rect" | "ellipse" | "circle" | "line" | "polyline"
                | "polygon" | "path" | "connector" | "caption" | "measure" | "control" | "event-listeners" => reader.skip(),
                _ => {}
            },
        }
    }
    content.text = writer.text;
    content
}

/// Read an annotation that was just opened.
fn note(reader: &mut Reader) -> Note {
    let depth = reader.depth();
    let (mut author, mut writer) = (String::new(), Writer::default());
    while reader.depth() >= depth {
        match reader.next_event() {
            None => break,
            Some(Event::Text(text)) => writer.push(&text),
            Some(Event::End { name: "p" | "h", .. }) => writer.after_space = true,
            Some(Event::End { .. }) => {}
            Some(Event::Start(tag)) => match tag.name {
                "creator" => author = reader.text().into_owned(),
                "date" | "date-string" | "creator-initials" => reader.skip(),
                _ => {
                    writer.special(&tag);
                }
            },
        }
    }
    Note { author, text: writer.text }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACES: &str = "xmlns:text='t' xmlns:office='o' xmlns:draw='d' xmlns:svg='s' xmlns:xlink='x' xmlns:dc='c'";

    fn cell(inside: &str) -> Content {
        read(&format!("<table:table-cell xmlns:table='tb' {SPACES}>{inside}</table:table-cell>"))
    }

    #[test]
    fn white_space_counts_once() {
        let content = cell("\n  <text:p> one\n   two<text:s text:c='3'/>three<text:tab/><text:line-break/>x</text:p>\n <text:p/><text:p>last &amp; end</text:p>");
        assert_eq!(content.text, "one two   three\t\nx\n\nlast & end");
    }

    #[test]
    fn styles_links_and_notes() {
        let content = cell(
            "<office:annotation><dc:creator>Ann</dc:creator><dc:date>2024-01-01</dc:date><text:p>first</text:p><text:p>second</text:p></office:annotation>\
             <text:p>a<text:span text:style-name='T1'>bc</text:span>d <text:a xlink:href='https://example.com/'>link</text:a></text:p>",
        );
        assert_eq!(content.text, "abcd link");
        assert_eq!(content.styles, [(1, Some("T1".into())), (3, None)]);
        assert_eq!(content.link.as_deref(), Some("https://example.com/"));
        assert_eq!(content.note, Some(Note { author: "Ann".into(), text: "first\nsecond".into() }));
    }

    #[test]
    fn pictures_but_not_from_elsewhere() {
        let frame = |href: &str| format!("<draw:frame draw:name='Logo' svg:x='1in' svg:y='0in' svg:width='2in' svg:height='0.5in'><draw:image xlink:href='{href}'><text:p>no</text:p></draw:image></draw:frame>");
        let content = cell(&frame("Pictures/1.png"));
        assert_eq!(content.frames, [Frame { image: "Pictures/1.png".into(), alt: "Logo".into(), place: [96.0, 0.0, 192.0, 48.0] }]);
        assert_eq!(content.text, "");
        for elsewhere in ["https://example.com/x.png", "file:///x.png", "../x.png", "/x.png"] {
            assert!(cell(&frame(elsewhere)).frames.is_empty());
        }
    }
}
