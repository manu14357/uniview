//! Writes small presentations of PowerPoint 97 to 2003.

use uniview_cfb::Writer;

pub fn words(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

pub fn shorts(numbers: &[i16]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

pub fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

pub fn record(version: u16, instance: u16, kind: u16, data: &[u8]) -> Vec<u8> {
    let head = [version | instance << 4, kind].map(u16::to_le_bytes).concat();
    [&head, &(data.len() as u32).to_le_bytes()[..], data].concat()
}

pub fn atom(kind: u16, data: &[u8]) -> Vec<u8> {
    record(0, 0, kind, data)
}

pub fn list(kind: u16, inside: &[Vec<u8>]) -> Vec<u8> {
    record(15, 0, kind, &inside.concat())
}

/// A text of a kind, such as 0 for titles, 1 for lists and 4 for others, with
/// what is said about it.
pub fn text(kind: u32, text: &str, more: &[Vec<u8>]) -> Vec<u8> {
    [atom(0x0F9F, &words(&[kind])), atom(0x0FA0, &wide(text)), more.concat()].concat()
}

/// The looks of a text of one paragraph. `paragraph` and `letters` begin with their masks.
pub fn looks(letters: usize, level: u16, paragraph: &[u8], run: &[u8]) -> Vec<u8> {
    let count = words(&[letters as u32 + 1]);
    atom(0x0FA1, &[&count, &level.to_le_bytes()[..], paragraph, &count, run].concat())
}

/// Letters in one size and colour; `color` is RGB with 0xFE on top, or the
/// number of one of the scheme on top.
pub fn letters(flags: u16, size: u16, color: u32) -> Vec<u8> {
    [&words(&[0x6_0007]), &flags.to_le_bytes()[..], &size.to_le_bytes(), &color.to_le_bytes()].concat()
}

#[derive(Clone, Default)]
pub struct Shape {
    pub id: u32,
    pub kind: u16,
    /// Left, top, right and bottom in pixels.
    pub place: [i16; 4],
    pub props: Vec<(u16, u32)>,
    /// 0: none.
    pub placeholder: u8,
    pub text: Vec<u8>,
    /// More records of the program, such as links.
    pub client: Vec<u8>,
}

impl Shape {
    pub fn bytes(&self) -> Vec<u8> {
        let flags = if self.props.iter().any(|(id, _)| *id == 0x301) { 0xA20 } else { 0xA00 };
        let mut inside = vec![record(2, self.kind, 0xF00A, &words(&[self.id, flags]))];
        if !self.props.is_empty() {
            let props: Vec<u8> = self.props.iter().flat_map(|(id, value)| [&id.to_le_bytes()[..], &value.to_le_bytes()].concat()).collect();
            inside.push(record(3, self.props.len() as u16, 0xF00B, &props));
        }
        let [left, top, right, bottom] = self.place.map(|pixels| pixels * 6);
        inside.push(atom(0xF010, &shorts(&[top, left, right, bottom])));
        let mut client = self.client.clone();
        if self.placeholder > 0 {
            client.extend(atom(0x0BC3, &[0, 0, 0, 0, self.placeholder, 0, 0, 0]));
        }
        inside.push(list(0xF011, &[client]));
        if !self.text.is_empty() {
            inside.push(list(0xF00D, &[self.text.clone()]));
        }
        list(0xF004, &inside)
    }
}

/// The shapes of a slide, and the fill of the slide itself.
pub fn drawing(shapes: &[Shape], background: &[(u16, u32)]) -> Vec<u8> {
    let group = list(0xF004, &[atom(0xF009, &[0; 16]), record(2, 0, 0xF00A, &words(&[1024, 5]))]);
    let shapes: Vec<Vec<u8>> = std::iter::once(group).chain(shapes.iter().map(Shape::bytes)).collect();
    let mut inside = vec![atom(0xF008, &words(&[2, 1025])), list(0xF003, &shapes)];
    if !background.is_empty() {
        inside.push(Shape { id: 1025, kind: 1, props: background.to_vec(), ..Shape::default() }.bytes());
    }
    list(0x040C, &[list(0xF002, &inside)])
}

pub const MASTER_ID: u32 = 0x8000_0000;

#[derive(Clone, Default)]
pub struct Page {
    pub shapes: Vec<Shape>,
    pub background: Vec<(u16, u32)>,
    /// 0 is a title slide.
    pub layout: u32,
    /// What it takes from its master: 1 shapes, 2 colours, 4 the background.
    pub takes: u16,
    /// Eight colours, red in the lowest byte.
    pub scheme: Option<[u32; 8]>,
    pub more: Vec<Vec<u8>>,
    /// Texts in the list of slides.
    pub outline: Vec<u8>,
    pub notes: &'static str,
}

impl Page {
    fn bytes(&self, kind: u16, notes: u32) -> Vec<u8> {
        let master = if kind == 0x03EE { MASTER_ID } else { 0 };
        let head = [words(&[self.layout, 0, 0, master, notes]), shorts(&[self.takes as i16, 0])].concat();
        let mut inside = vec![record(2, 0, if kind == 0x03F0 { 0x03F1 } else { 0x03EF }, &head)];
        inside.extend(self.more.clone());
        inside.push(drawing(&self.shapes, &self.background));
        if let Some(scheme) = self.scheme {
            inside.push(record(0, 1, 0x07F0, &words(&scheme)));
        }
        list(kind, &inside)
    }
}

pub struct Ppt {
    pub master: Page,
    pub slides: Vec<Page>,
    pub fonts: Vec<&'static str>,
    /// More records of the document.
    pub document: Vec<Vec<u8>>,
    /// Title slides have no number and footer.
    pub plain_titles: bool,
}

impl Default for Ppt {
    fn default() -> Self {
        Self { master: Page::default(), slides: Vec::new(), fonts: vec!["Arial", "Times New Roman"], document: Vec::new(), plain_titles: false }
    }
}

impl Ppt {
    /// The document, the master, the slides and their notes, in this order.
    pub fn objects(&self) -> Vec<Vec<u8>> {
        let size = words(&[5760, 4320, 4320, 5760, 1, 2, 0, 0]);
        let head = record(1, 0, 0x03E9, &[&size[..], &[1, 0, 0, 0, 0, u8::from(self.plain_titles), 0, 0]].concat());
        let font = |(i, name): (usize, &&str)| {
            let mut data = wide(name);
            data.resize(68, 0);
            record(0, i as u16, 0x0FB7, &data)
        };
        let fonts: Vec<_> = self.fonts.iter().enumerate().map(font).collect();
        let entry = |object: u32, id: u32| atom(0x03F3, &words(&[object, 0, 0, id, 0]));
        let count = self.slides.len() as u32;
        let slides: Vec<u8> = (0..count).flat_map(|i| [entry(3 + i, 256 + i), self.slides[i as usize].outline.clone()].concat()).collect();
        let notes: Vec<u8> = (0..count).flat_map(|i| entry(3 + count + i, 900 + i)).collect();
        let document = [
            vec![head, list(0x03F2, &[list(0x07D5, &fonts)]), record(15, 1, 0x0FF0, &entry(2, MASTER_ID)), record(15, 0, 0x0FF0, &slides)],
            vec![record(15, 2, 0x0FF0, &notes)],
            self.document.clone(),
        ];
        let mut objects = vec![list(0x03E8, &document.concat()), self.master.bytes(0x03F8, 0)];
        objects.extend((0..count).map(|i| self.slides[i as usize].bytes(0x03EE, 900 + i)));
        objects.extend(self.slides.iter().map(|slide| {
            let body = Shape { id: 5, kind: 1, placeholder: 12, text: text(2, slide.notes, &[]), ..Shape::default() };
            Page { shapes: vec![body], ..Page::default() }.bytes(0x03F0, 0)
        }));
        objects
    }

    pub fn bytes(&self) -> Vec<u8> {
        file(&self.objects(), 0)
    }
}

/// A file from its objects; `protection` is the number of the one that says
/// how it is protected, or 0.
pub fn file(objects: &[Vec<u8>], protection: u32) -> Vec<u8> {
    let (mut main, mut places) = (Vec::new(), vec![(objects.len() as u32) << 20 | 1]);
    for object in objects {
        places.push(main.len() as u32);
        main.extend(object);
    }
    let directory = main.len() as u32;
    main.extend(atom(0x1772, &words(&places)));
    let edit = main.len() as u32;
    main.extend(atom(0x0FF5, &words(&[256, 0x0300_0000, 0, directory, 1, 99, 0, protection])));
    let user = atom(0x0FF6, &words(&[20, 0xE391_C05F, edit, 0, 0]));
    Writer::new().stream("PowerPoint Document", &main).stream("Current User", &user).finish()
}
