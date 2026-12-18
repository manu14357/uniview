//! A segment: the records of one part of a design, and the list of their
//! types in the file next to it.

/// A kind of record. Only some letters of its name are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kind(pub &'static str);

pub const COMPONENT: Kind = Kind("E03784ED-5E19-4E14");
pub const OCCURRENCE: Kind = Kind("CE2913AA-CFE0-4F04");
pub const POSE: Kind = Kind("3B6814F4-D87B-46BD");
pub const HIDDEN: Kind = Kind("2BB3BB69-B0FD-4D56");
pub const BODY: Kind = Kind("D3937028-C20C-4E65");
pub const BODY_LIST: Kind = Kind("CD57BC48-50EC-47DC");
pub const BODY_MAP: Kind = Kind("74CA4562-59F8-4C97");
pub const SNAPSHOT_MAP: Kind = Kind("40DCC3F41D-E94F-B3B1");
pub const BODY_NODE: Kind = Kind("D26351F0-5940-4D23");
pub const SCENE_NODE: Kind = Kind("702b9cd2-537c-429e");
pub const SETTINGS: Kind = Kind("23FD63FB-4EBE-4c85");
pub const NAME_SPACE: Kind = Kind("904F885E-D859-4755");
pub const MESH_BODY: Kind = Kind("EA90DA22-556C-4C61");
pub const MESH_ID: Kind = Kind("A8338A26-5436-433C");
pub const LOOK: Kind = Kind("10506394-5BEB-4090");
pub const MESH_LIST: Kind = Kind("443807AD-8025-41A3");

pub struct Segment<'a> {
    data: &'a [u8],
    /// For each type the numbers of its records.
    types: Vec<(&'a [u8], Vec<u64>)>,
    /// In the order of their numbers.
    records: Vec<Record>,
}

#[derive(Clone, Copy)]
struct Record {
    number: u64,
    start: usize,
    end: usize,
    kind: usize,
}

/// Where a reference leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub record: u64,
    /// For a record of another document the name of the link to that.
    pub document: Option<String>,
    /// The record is of this document, but not of this segment.
    pub elsewhere: bool,
}

impl Link {
    pub fn local(&self) -> Option<u64> {
        (self.document.is_none() && !self.elsewhere).then_some(self.record)
    }
}

impl<'a> Segment<'a> {
    /// `meta` is the list of records, `bulk` the records themselves.
    pub fn open(meta: &'a [u8], bulk: &'a [u8]) -> Option<Self> {
        let mut c = Fields { data: meta, at: 0 };
        (c.short_text()?, c.u32()?, c.text()?);
        // One more number, or three in newer files.
        let more = if c.u32()? == 1234 { 3 } else { 1 };
        (0..more).try_for_each(|_| c.u32().map(drop))?;
        (c.short_text()?, c.short_text()?, c.u32()?, c.u32()?);
        let count = c.count(20)?;
        let mut types = Vec::with_capacity(count);
        for _ in 0..count {
            let name = c.short_text()?;
            (c.short_text()?, c.u32()?, c.short_text()?);
            types.push((name, c.numbers()?));
        }
        c.numbers()?;
        let count = c.count(16)?;
        let mut places = Vec::with_capacity(count);
        for _ in 0..count {
            places.push((c.u64()?, usize::try_from(c.u64()?).ok()?));
        }
        let mut records = Vec::with_capacity(count);
        for (i, (number, start)) in places.iter().enumerate() {
            let end = places.get(i + 1).map_or(bulk.len(), |next| next.1).min(bulk.len());
            if *start < end {
                records.push(Record { number: *number, start: *start, end, kind: usize::MAX });
            }
        }
        records.sort_by_key(|r| r.number);
        let mut segment = Self { data: bulk, types, records };
        for kind in 0..segment.types.len() {
            for i in 0..segment.types[kind].1.len() {
                if let Some(at) = segment.find(segment.types[kind].1[i]) {
                    segment.records[at].kind = kind;
                }
            }
        }
        Some(segment)
    }

    /// The records of a kind, in the order of the file.
    pub fn of(&self, kind: Kind) -> impl Iterator<Item = u64> + '_ {
        self.types.iter().filter(move |t| is_kind(t.0, kind)).flat_map(|t| t.1.iter().copied())
    }

    fn find(&self, record: u64) -> Option<usize> {
        self.records.binary_search_by_key(&record, |r| r.number).ok()
    }

    pub fn is(&self, record: u64, kind: Kind) -> bool {
        self.find(record).and_then(|at| self.types.get(self.records[at].kind)).is_some_and(|t| is_kind(t.0, kind))
    }

    pub fn bytes(&self, record: u64) -> Option<&'a [u8]> {
        let record = &self.records[self.find(record)?];
        self.data.get(record.start..record.end)
    }

    /// Opens a record behind its number and name.
    pub fn fields(&self, record: u64) -> Option<Fields<'a>> {
        let mut c = Fields { data: self.bytes(record)?, at: 0 };
        (c.short_text()?, c.u64()?, c.short_text()?);
        Some(c)
    }

    /// All records of a kind that a record names, each once.
    pub fn named_by(&self, record: u64, kind: Kind) -> Vec<u64> {
        let mut found = Vec::new();
        let Some(mut c) = self.fields(record) else { return found };
        while let Some(rest) = c.data.get(c.at..).filter(|rest| rest.len() >= 11) {
            if rest[0] == 1 && rest[8] == 0 {
                let mut ahead = c;
                if let Some(target) = ahead.link().flatten().and_then(|link| link.local()).filter(|target| self.is(*target, kind)) {
                    if !found.contains(&target) {
                        found.push(target);
                    }
                    c = ahead;
                    continue;
                }
            }
            c.at += 1;
        }
        found
    }
}

/// Reads fields one after another; `None` at the end or where something else
/// is.
#[derive(Clone, Copy)]
pub struct Fields<'a> {
    pub data: &'a [u8],
    pub at: usize,
}

impl<'a> Fields<'a> {
    pub fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let found = self.data.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(found)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.bytes(1).map(|b| b[0])
    }

    pub fn flag(&mut self) -> Option<bool> {
        self.u8().and_then(|b| (b < 2).then_some(b == 1))
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.bytes(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn u64(&mut self) -> Option<u64> {
        Some(u64::from(self.u32()?) | u64::from(self.u32()?) << 32)
    }

    pub fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }

    pub fn f64(&mut self) -> Option<f64> {
        self.u64().map(f64::from_bits)
    }

    /// A number of things that take at least `size` bytes each.
    pub fn count(&mut self, size: usize) -> Option<usize> {
        let count = self.u32()? as usize;
        (count <= (self.data.len() - self.at) / size).then_some(count)
    }

    fn numbers(&mut self) -> Option<Vec<u64>> {
        let count = self.count(8)?;
        (0..count).map(|_| self.u64()).collect()
    }

    /// A text of one byte per letter.
    pub fn short_text(&mut self) -> Option<&'a [u8]> {
        let count = self.count(1)?;
        self.bytes(count)
    }

    /// A text of two bytes per letter.
    pub fn text(&mut self) -> Option<String> {
        let count = self.count(2)?;
        let units = self.bytes(count * 2)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        char::decode_utf16(units).collect::<Result<String, _>>().ok()
    }

    /// A text of two bytes per letter that can be shown.
    pub fn name(&mut self) -> Option<String> {
        self.text().filter(|text| text.len() < 2000 && !text.chars().any(|c| c < ' '))
    }

    /// A text that names a record or a thing in the whole world.
    pub fn id(&mut self) -> Option<String> {
        let mut ahead = *self;
        if ahead.u32()? != 36 {
            return None;
        }
        let text = self.text()?;
        is_id(&text).then_some(text)
    }

    /// A name that begins like an id.
    pub fn id_like(&mut self) -> Option<String> {
        self.name().filter(|name| name.get(..36).is_some_and(is_id))
    }

    /// A reference. `Some(None)` leads nowhere.
    pub fn link(&mut self) -> Option<Option<Link>> {
        if !self.flag()? {
            return Some(None);
        }
        let record = self.u64()?;
        self.kind_name();
        let mut link = Link { record, document: None, elsewhere: false };
        if !self.flag()? {
            link.elsewhere = self.flag()?;
            if link.elsewhere {
                self.u32()?;
            }
            return Some(Some(link));
        }
        // Older files have the number of the occurrence here, newer ones the
        // segment and the document.
        let mut older = *self;
        if let Some(name) = older.older_link() {
            *self = older;
            link.document = Some(name);
            return Some(Some(link));
        }
        (self.u32()?, self.id()?);
        if self.flag()? {
            link.elsewhere = true;
            return Some(Some(link));
        }
        self.kind_name();
        link.document = Some(self.text()?);
        if self.flag()? {
            (self.text()?, self.text()?);
        }
        Some(Some(link))
    }

    /// The end of a reference of older files. They do not name the link, so it
    /// is named by its number.
    fn older_link(&mut self) -> Option<String> {
        let occurrence = self.u64()?;
        (self.u8()? == 0).then_some(())?;
        self.kind_name()?;
        (self.u8()? == 0).then(|| format!("#{occurrence}"))
    }

    /// The kind of the record that a reference leads to, which may be left out.
    fn kind_name(&mut self) -> Option<&'a [u8]> {
        let mut ahead = *self;
        let name = ahead.short_text().filter(|name| name.len() == 36 && name.iter().all(|b| *b == b'-' || b.is_ascii_hexdigit()))?;
        *self = ahead;
        Some(name)
    }

    /// Properties that any record can have before its own fields.
    pub fn properties(&mut self) -> Option<()> {
        if self.flag()? {
            for _ in 0..self.count(9)? {
                self.short_text()?;
                match self.short_text()? {
                    b"IntrinsicMetaTypebool" => drop(self.u8()?),
                    b"IntrinsicMetaTypeHString" => drop(self.text()?),
                    b"IntrinsicMetaTypeuint64" | b"IntrinsicMetaTypeint64" | b"IntrinsicMetaTypedouble" => drop(self.u64()?),
                    b"IntrinsicMetaTypeuint32" | b"IntrinsicMetaTypeint32" | b"IntrinsicMetaTypeint" => drop(self.u32()?),
                    _ => return None,
                }
            }
        }
        Some(())
    }

    /// References that each have a number behind them.
    pub fn path(&mut self) -> Option<Vec<Link>> {
        let mut path = Vec::new();
        if self.flag()? {
            for _ in 0..self.count(5)? {
                let link = self.link()?;
                self.u32()?;
                path.extend(link);
            }
        }
        Some(path)
    }

    /// A placement, stored only if it is not the one that changes nothing.
    /// Lengths become millimetres.
    pub fn placement(&mut self) -> Option<uniview_model::Placement> {
        if self.flag()? {
            return Some(uniview_model::IDENTITY);
        }
        self.matrix()
    }

    pub fn matrix(&mut self) -> Option<uniview_model::Placement> {
        let mut rows = [[0.0; 4]; 4];
        for value in rows.iter_mut().flatten() {
            *value = self.f64().filter(|value| value.abs() < 1e9)?;
        }
        let [a, b, c, last] = rows;
        (last == [0.0, 0.0, 0.0, 1.0]).then(|| [a, b, c].map(|row| [row[0], row[1], row[2], row[3] * 10.0]))
    }
}

/// Files write the names of kinds in small or capital letters.
fn is_kind(name: &[u8], kind: Kind) -> bool {
    name.get(..kind.0.len()).is_some_and(|start| start.eq_ignore_ascii_case(kind.0.as_bytes()))
}

pub fn is_id(text: &str) -> bool {
    text.len() == 36 && text.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}
