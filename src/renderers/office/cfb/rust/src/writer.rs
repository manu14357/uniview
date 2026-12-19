//! Builds compound files: for tests, and for a document inside another one
//! that is to be saved as a file of its own.

use crate::container::EntryKind;

const FREE: u32 = 0xffff_ffff;
const END: u32 = 0xffff_fffe;
const FAT: u32 = 0xffff_fffd;
const DIFAT: u32 = 0xffff_fffc;

struct Node {
    name: String,
    kind: EntryKind,
    data: Vec<u8>,
    children: Vec<usize>,
}

/// Builds a compound file from streams given by their path.
pub struct Writer {
    nodes: Vec<Node>,
    shift: u32,
    class_id: [u8; 16],
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Writer {
    /// A file of version 3, with sectors of 512 bytes.
    pub fn new() -> Self {
        let root = Node { name: "Root Entry".into(), kind: EntryKind::Storage, data: Vec::new(), children: Vec::new() };
        Writer { nodes: vec![root], shift: 9, class_id: [0; 16] }
    }

    /// Version 4, with sectors of 4096 bytes.
    pub fn version_4(mut self) -> Self {
        self.shift = 12;
        self
    }

    /// The class of the file: the program it belongs to.
    pub fn class_id(mut self, class_id: [u8; 16]) -> Self {
        self.class_id = class_id;
        self
    }

    /// Add a stream, and the storages on the way to it. Names may have up to 31 characters.
    pub fn stream(mut self, path: &str, data: &[u8]) -> Self {
        let at = self.node(path, EntryKind::Stream);
        self.nodes[at].data = data.to_vec();
        self
    }

    /// Add an empty storage.
    pub fn storage(mut self, path: &str) -> Self {
        self.node(path, EntryKind::Storage);
        self
    }

    fn node(&mut self, path: &str, kind: EntryKind) -> usize {
        let mut at = 0;
        let names: Vec<&str> = path.split('/').collect();
        for (i, name) in names.iter().enumerate() {
            let kind = if i + 1 == names.len() { kind } else { EntryKind::Storage };
            let found = self.nodes[at].children.iter().copied().find(|&c| self.nodes[c].name == *name);
            at = found.unwrap_or_else(|| {
                self.nodes.push(Node { name: (*name).to_owned(), kind, data: Vec::new(), children: Vec::new() });
                let new = self.nodes.len() - 1;
                self.nodes[at].children.push(new);
                new
            });
        }
        at
    }

    pub fn finish(mut self) -> Vec<u8> {
        let size = 1usize << self.shift;
        let mut body: Vec<u8> = Vec::new();
        let mut fat: Vec<u32> = Vec::new();
        let mut mini = Vec::new();
        let mut mini_fat: Vec<u32> = Vec::new();
        let mut starts = vec![END; self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate().filter(|(_, node)| !node.data.is_empty()) {
            starts[i] = if node.data.len() < 4096 {
                append(&mut mini, &mut mini_fat, &node.data, 64)
            } else {
                append(&mut body, &mut fat, &node.data, size)
            };
        }
        let mut mini_start = END;
        let mut mini_sectors = 0;
        if !mini.is_empty() {
            starts[0] = append(&mut body, &mut fat, &mini, size);
            mini_fat.resize(mini_fat.len().next_multiple_of(size / 4), FREE);
            mini_sectors = mini_fat.len() * 4 / size;
            mini_start = append(&mut body, &mut fat, &bytes_of(&mini_fat), size);
        }
        self.nodes[0].data = mini;
        let directory = self.directory(&starts);
        let directory_start = append(&mut body, &mut fat, &directory, size);

        // The table describes its own sectors, and those that list them.
        let per = size / 4;
        let (mut tables, mut lists) = (0, 0);
        loop {
            let wanted = (fat.len() + tables + lists).div_ceil(per);
            let wanted_lists = wanted.saturating_sub(109).div_ceil(per - 1);
            if (wanted, wanted_lists) == (tables, lists) {
                break;
            }
            (tables, lists) = (wanted, wanted_lists);
        }
        let first = fat.len() as u32;
        fat.extend(std::iter::repeat_n(FAT, tables));
        fat.extend(std::iter::repeat_n(DIFAT, lists));
        fat.resize(tables * per, FREE);
        body.extend(bytes_of(&fat));
        let places: Vec<u32> = (first..first + tables as u32).collect();
        let (in_header, rest) = places.split_at(places.len().min(109));
        for (i, chunk) in rest.chunks(per - 1).enumerate() {
            let mut words = chunk.to_vec();
            words.resize(per - 1, FREE);
            words.push(if i + 1 < lists { first + (tables + i + 1) as u32 } else { END });
            body.extend(bytes_of(&words));
        }

        let mut out = vec![0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
        out.resize(24, 0);
        let version: u16 = if self.shift == 12 { 4 } else { 3 };
        for value in [0x3e, version, 0xfffe, self.shift as u16, 6] {
            out.extend(value.to_le_bytes());
        }
        out.resize(40, 0);
        out.extend(bytes_of(&[
            if version == 4 { (directory.len() / size) as u32 } else { 0 },
            tables as u32,
            directory_start,
            0,
            4096,
            mini_start,
            mini_sectors as u32,
            if lists > 0 { first + tables as u32 } else { END },
            lists as u32,
        ]));
        out.extend(bytes_of(in_header));
        out.resize(512, 0xff);
        out.resize(size, 0);
        out.extend(body);
        out
    }

    fn directory(&self, starts: &[u32]) -> Vec<u8> {
        let mut links = vec![[FREE; 3]; self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            let mut children = node.children.clone();
            children.sort_by_key(|&c| (self.nodes[c].name.encode_utf16().count(), self.nodes[c].name.to_uppercase()));
            links[i][2] = balance(&children, &mut links);
        }
        let mut out = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            let mut entry = [0u8; 128];
            let units: Vec<u16> = node.name.encode_utf16().take(31).collect();
            entry[..units.len() * 2].copy_from_slice(&units.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>());
            entry[64] = (units.len() * 2 + 2) as u8;
            entry[66] = match (i, node.kind) {
                (0, _) => 5,
                (_, EntryKind::Storage) => 1,
                _ => 2,
            };
            entry[67] = 1;
            entry[68..80].copy_from_slice(&bytes_of(&links[i]));
            if i == 0 {
                entry[80..96].copy_from_slice(&self.class_id);
            }
            entry[116..120].copy_from_slice(&starts[i].to_le_bytes());
            entry[120..128].copy_from_slice(&(node.data.len() as u64).to_le_bytes());
            out.extend(entry);
        }
        while out.len() % (1 << self.shift) != 0 {
            let mut empty = [0u8; 128];
            empty[68..80].fill(0xff);
            out.extend(empty);
        }
        out
    }
}

fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// Put data in sectors of their own and chain them; gives the first one.
fn append(body: &mut Vec<u8>, table: &mut Vec<u32>, data: &[u8], size: usize) -> u32 {
    let first = table.len() as u32;
    let count = data.len().div_ceil(size) as u32;
    table.extend((1..count).map(|i| first + i));
    table.push(END);
    body.extend_from_slice(data);
    body.resize(table.len() * size, 0);
    first
}

/// Link sorted siblings as a balanced binary tree; gives its top.
fn balance(children: &[usize], links: &mut [[u32; 3]]) -> u32 {
    let middle = children.len() / 2;
    let Some(&top) = children.get(middle) else { return FREE };
    links[top][0] = balance(&children[..middle], links);
    links[top][1] = balance(&children[middle + 1..], links);
    top as u32
}
