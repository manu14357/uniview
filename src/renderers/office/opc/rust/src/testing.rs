//! Writes small archives and packages for tests; other crates get it with the
//! `testing` feature.

/// An archive being written.
#[derive(Default)]
pub struct Zip {
    bytes: Vec<u8>,
    directory: Vec<u8>,
    count: usize,
}

impl Zip {
    pub fn stored(self, name: &str, data: &[u8]) -> Self {
        self.add(name, 0, data, data.len(), false)
    }

    pub fn deflated(self, name: &str, data: &[u8]) -> Self {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        self.add(name, 8, &packed, data.len(), false)
    }

    /// Deflated, with the sizes after the data instead of in the local header.
    pub fn described(self, name: &str, data: &[u8]) -> Self {
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        self.add(name, 8, &packed, data.len(), true)
    }

    fn add(mut self, name: &str, method: u16, data: &[u8], size: usize, described: bool) -> Self {
        let at = self.bytes.len() as u32;
        let sizes = [0, data.len() as u32, size as u32].map(u32::to_le_bytes).concat();
        let flags = if described { 8u16 } else { 0 };
        let common = [&20u16.to_le_bytes()[..], &flags.to_le_bytes(), &method.to_le_bytes(), &[0; 4]].concat();
        let length = (name.len() as u16).to_le_bytes();
        self.bytes.extend(b"PK\x03\x04");
        self.bytes.extend(&common);
        self.bytes.extend(if described { &[0; 12] } else { &sizes[..] });
        self.bytes.extend(length);
        self.bytes.extend([0; 2]);
        self.bytes.extend(name.as_bytes());
        self.bytes.extend(data);
        if described {
            self.bytes.extend(b"PK\x07\x08");
            self.bytes.extend(&sizes);
        }
        self.directory.extend(b"PK\x01\x02\x14\0");
        self.directory.extend(&common);
        self.directory.extend(&sizes);
        self.directory.extend(length);
        self.directory.extend([0; 12]);
        self.directory.extend(at.to_le_bytes());
        self.directory.extend(name.as_bytes());
        self.count += 1;
        self
    }

    pub fn finish(mut self) -> Vec<u8> {
        let start = self.bytes.len() as u32;
        self.bytes.extend(&self.directory);
        self.bytes.extend(b"PK\x05\x06\0\0\0\0");
        self.bytes.extend([(self.count as u16).to_le_bytes(); 2].concat());
        self.bytes.extend((self.directory.len() as u32).to_le_bytes());
        self.bytes.extend(start.to_le_bytes());
        self.bytes.extend([0; 2]);
        self.bytes
    }

    /// The same with the end records of a very large archive.
    pub fn finish_zip64(mut self) -> Vec<u8> {
        let start = self.bytes.len() as u64;
        self.bytes.extend(&self.directory);
        let record = self.bytes.len() as u64;
        self.bytes.extend(b"PK\x06\x06");
        self.bytes.extend(44u64.to_le_bytes());
        self.bytes.extend([0; 12]);
        self.bytes.extend([(self.count as u64).to_le_bytes(); 2].concat());
        self.bytes.extend((self.directory.len() as u64).to_le_bytes());
        self.bytes.extend(start.to_le_bytes());
        self.bytes.extend(b"PK\x06\x07\0\0\0\0");
        self.bytes.extend(record.to_le_bytes());
        self.bytes.extend(1u32.to_le_bytes());
        self.bytes.extend(b"PK\x05\x06\0\0\0\0");
        self.bytes.extend([0xFF; 12]);
        self.bytes.extend([0; 2]);
        self.bytes
    }
}

/// A deflated archive of text files.
pub fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    files.iter().fold(Zip::default(), |zip, (name, text)| zip.deflated(name, text.as_bytes())).finish()
}

/// Seeded random numbers for tests that damage files (xorshift).
pub struct Random(pub u64);

impl Random {
    pub fn number(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.number() % limit.max(1) as u64) as usize
    }

    /// `bytes` with some of them changed, or cut off.
    pub fn damaged(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        if self.below(4) == 0 {
            out.truncate(self.below(bytes.len()));
        }
        for _ in 0..self.below(12) {
            let at = self.below(out.len());
            if let Some(byte) = out.get_mut(at) {
                *byte = self.number() as u8;
            }
        }
        out
    }
}
