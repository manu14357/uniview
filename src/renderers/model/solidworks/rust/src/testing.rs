//! Writes the pieces of SolidWorks files for tests, also for those of drawings.

const CLASS: [u8; 2] = [0xff, 0xff];

/// Joins numbers, texts and bytes as they are in the streams.
#[derive(Default, Clone)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn u16(self, value: u16) -> Self {
        self.raw(&value.to_le_bytes())
    }

    pub fn u32s(self, values: &[u32]) -> Self {
        values.iter().fold(self, |all, value| all.raw(&value.to_le_bytes()))
    }

    pub fn f64s(self, values: &[f64]) -> Self {
        values.iter().fold(self, |all, value| all.raw(&value.to_le_bytes()))
    }

    pub fn zeros(self, count: usize) -> Self {
        self.raw(&vec![0; count])
    }

    pub fn text(self, text: &str) -> Self {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.raw(&[0xff, 0xfe, 0xff, (units.len() / 2) as u8]).raw(&units)
    }

    pub fn class(self, name: &str) -> Self {
        self.raw(&CLASS).u16(1).u16(name.len() as u16).raw(name.as_bytes())
    }
}

/// Deflate data that is not made smaller.
pub fn stored(data: &[u8]) -> Vec<u8> {
    let blocks = data.chunks(60_000).enumerate().fold(Bytes::default(), |all, (i, part)| {
        let length = part.len() as u16;
        all.raw(&[u8::from((i + 1) * 60_000 >= data.len())]).u16(length).u16(!length).raw(part)
    });
    blocks.0
}

/// Streams in the newer container, packed without getting smaller.
pub fn block_file(streams: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut file, mut list) = (Bytes::default().zeros(8), Bytes::default());
    for (name, data) in streams {
        let name: Vec<u8> = name.bytes().map(|b| b.rotate_left(4)).collect();
        let packed = Bytes(stored(data));
        let sizes = [packed.0.len() as u32, data.len() as u32];
        let at = file.0.len() as u32 - 8;
        list = list.zeros(10).u16(8).zeros(8).u32s(&sizes).u16(name.len() as u16).zeros(12).u32s(&[at]).raw(&name);
        file = file.zeros(26).u16(name.len() as u16).u16(0).raw(&name).raw(&packed.0);
    }
    let (start, count) = (file.0.len() as u32 - 8, streams.len() as u16);
    file.raw(&list.0).zeros(8).u16(count).u16(count).u32s(&[list.0.len() as u32, start]).u16(0).0
}

/// A compound file with these streams, each in the folder named with it.
pub fn compound(streams: &[(&str, &str, &[u8])]) -> Vec<u8> {
    const SECTOR: usize = 512;
    const END: u32 = 0xffff_fffe;
    const FREE: u32 = 0xffff_ffff;
    let entry = |name: &str, kind: u8, links: [u32; 3], start: u32, size: usize| {
        let units: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let raw = Bytes::default().raw(&units).zeros(64 - units.len()).u16(units.len() as u16).raw(&[kind, 1]).u32s(&links).zeros(36);
        raw.u32s(&[start, size as u32, 0]).0
    };
    // Sector 0 is the table, then come the directory and the streams, which
    // are all large enough for sectors of their own.
    let directory = (2 + 2 * streams.len()).div_ceil(4);
    let mut entries = vec![entry("Root Entry", 5, [FREE, FREE, 1], END, 0), entry("ModelStamps", 2, [FREE, 2, FREE], END, 0)];
    let mut table: Vec<u32> = vec![0xffff_fffd];
    table.extend((2..=directory as u32).chain([END]));
    let mut data = Vec::new();
    for (i, (name, folder, stream)) in streams.iter().enumerate() {
        let mut stream = stream.to_vec();
        stream.resize(stream.len().max(4096).next_multiple_of(SECTOR), 0);
        let first = table.len() as u32;
        table.extend((first + 1..first + (stream.len() / SECTOR) as u32).chain([END]));
        let at = entries.len() as u32;
        let next = if i + 1 < streams.len() { at + 2 } else { FREE };
        entries.push(entry(folder, 1, [FREE, next, at + 1], 0, 0));
        entries.push(entry(name, 2, [FREE, FREE, FREE], first, stream.len()));
        data.extend(stream);
    }
    entries.resize(directory * 4, vec![0; 128]);
    assert!(table.len() <= SECTOR / 4);
    table.resize(SECTOR / 4, FREE);
    let header = Bytes::default().raw(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]).zeros(16).u16(0x3e).u16(3).u16(0xfffe).u16(9).u16(6);
    let header = header.zeros(10).u32s(&[1, 1, 0, 4096, END, 0, END, 0, 0]).u32s(&[FREE; 108]);
    let table: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
    [header.0, table, entries.concat(), data].concat()
}
