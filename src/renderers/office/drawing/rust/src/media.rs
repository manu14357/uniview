//! The pictures of a document. Each has a number; its bytes are only read when
//! the page asks for them.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use uniview_opc::unpack::gunzip;
use uniview_opc::Package;

use crate::metafile::Metafile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Webp,
    Svg,
    /// Browsers cannot show it: [`Media::file`] decodes it.
    Tiff,
    /// Drawing commands: [`crate::metafile`] paints them into the list.
    Emf,
    Wmf,
    Unknown,
}

/// What the first bytes of a picture say. Sizes are 0 if they say nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureInfo {
    pub kind: PictureKind,
    /// In its own pixels.
    pub width: u32,
    pub height: u32,
    /// Its pixels per CSS pixel (96 per inch) when it is printed.
    pub density: f32,
}

/// A picture as the page gets it.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureFile<'a> {
    pub mime: &'static str,
    pub bytes: Cow<'a, [u8]>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
enum Source {
    Part(String),
    Bytes(Rc<[u8]>),
}

/// All pictures of one document that were asked for so far.
#[derive(Debug, Default)]
pub struct Media {
    sources: RefCell<Vec<Source>>,
    known: RefCell<HashMap<String, (u32, Cell<Option<PictureInfo>>)>>,
    metafiles: RefCell<HashMap<u32, Option<Rc<Metafile>>>>,
}

/// Where the bytes of the pictures of a document are.
#[derive(Clone, Copy)]
pub struct PictureSource<'a> {
    pub media: &'a Media,
    /// Old files have none: their pictures are all in memory.
    pub package: Option<&'a Package>,
}

/// How much of a picture is unpacked to find out its size.
const HEAD: usize = 64 << 10;

impl Media {
    /// The number of a picture in a part of the package.
    pub fn part(&self, name: &str) -> u32 {
        if let Some((number, _)) = self.known.borrow().get(name) {
            return *number;
        }
        let number = self.add(Source::Part(name.to_string()));
        self.known.borrow_mut().insert(name.to_string(), (number, Cell::new(None)));
        number
    }

    /// The number of a picture that is in memory, such as one inside a metafile.
    pub fn bytes(&self, bytes: impl Into<Rc<[u8]>>) -> u32 {
        self.add(Source::Bytes(bytes.into()))
    }

    fn add(&self, source: Source) -> u32 {
        let mut sources = self.sources.borrow_mut();
        sources.push(source);
        sources.len() as u32 - 1
    }

    /// What the picture in this part is.
    pub fn info(&self, package: &Package, name: &str) -> PictureInfo {
        self.part(name);
        let known = self.known.borrow();
        let cell = known.get(name).map(|(_, info)| info);
        if let Some(info) = cell.and_then(Cell::get) {
            return info;
        }
        let mut head = Vec::new();
        if let Ok(mut stream) = package.stream(name) {
            while head.len() < HEAD && stream.read_more(&mut head) {}
        }
        let info = probe(&unpacked(Cow::Owned(head)));
        if let Some(cell) = cell {
            cell.set(Some(info));
        }
        info
    }

    /// What a picture made of drawing commands paints. Read once.
    pub fn metafile(&self, package: &Package, name: &str) -> Option<Rc<Metafile>> {
        self.metafile_at(Some(package), self.part(name))
    }

    /// The same for a picture by its number, also without a package.
    pub fn metafile_at(&self, package: Option<&Package>, number: u32) -> Option<Rc<Metafile>> {
        if let Some(known) = self.metafiles.borrow().get(&number) {
            return known.clone();
        }
        let read = self.read(package, number).and_then(|bytes| Metafile::read(&bytes, self)).map(Rc::new);
        self.metafiles.borrow_mut().insert(number, read.clone());
        read
    }

    fn read<'a>(&self, package: Option<&'a Package>, number: u32) -> Option<Cow<'a, [u8]>> {
        let source = self.sources.borrow().get(number as usize)?.clone();
        Some(unpacked(match source {
            Source::Part(name) => package?.read(&name).ok()?,
            Source::Bytes(bytes) => Cow::Owned(bytes.to_vec()),
        }))
    }

    /// The bytes of a picture for the page. `None` if it has no such number or
    /// browsers cannot show it.
    pub fn file<'a>(&self, package: Option<&'a Package>, number: u32) -> Option<PictureFile<'a>> {
        let bytes = self.read(package, number)?;
        let PictureInfo { kind, width, height, .. } = probe(&bytes);
        let mime = match kind {
            PictureKind::Png => "image/png",
            PictureKind::Jpeg => "image/jpeg",
            PictureKind::Gif => "image/gif",
            PictureKind::Bmp => "image/bmp",
            PictureKind::Webp => "image/webp",
            PictureKind::Svg => "image/svg+xml",
            PictureKind::Tiff => "image/tiff",
            PictureKind::Emf | PictureKind::Wmf | PictureKind::Unknown => return None,
        };
        Some(PictureFile { mime, bytes, width, height })
    }
}

/// Some pictures are in gzip: `.emz`, `.wmz` and `.svgz`.
fn unpacked(bytes: Cow<[u8]>) -> Cow<[u8]> {
    gunzip(&bytes).map_or(bytes, Cow::Owned)
}

fn be16(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?)))
}

fn le16(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?)))
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn le32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// What kind of picture this is, whatever its name says, and how large.
pub fn probe(data: &[u8]) -> PictureInfo {
    use PictureKind::*;
    let (kind, size) = match data {
        [0x89, b'P', b'N', b'G', ..] => (Png, png(data)),
        [0xFF, 0xD8, ..] => (Jpeg, jpeg(data)),
        [b'G', b'I', b'F', b'8', ..] => (Gif, le16(data, 6).zip(le16(data, 8)).map(|(w, h)| (w, h, 1.0))),
        [b'B', b'M', ..] => (Bmp, bmp(data)),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => (Webp, webp(data)),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => (Tiff, None),
        [0xD7, 0xCD, 0xC6, 0x9A, ..] => (Wmf, None),
        [1 | 2, 0, 9, 0, 0, 1 | 3, ..] => (Wmf, None),
        _ if le32(data, 0) == Some(1) && data.get(40..44) == Some(b" EMF") => (Emf, None),
        _ if is_svg(data) => (Svg, None),
        _ => (Unknown, None),
    };
    let (width, height, density) = size.unwrap_or((0, 0, 1.0));
    let density = if density.is_finite() && (0.05..100.0).contains(&density) { density } else { 1.0 };
    PictureInfo { kind, width, height, density }
}

fn is_svg(data: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]);
    head.trim_start_matches('\u{feff}').trim_start().starts_with('<') && head.contains("<svg")
}

/// 96 pixels per inch, for densities given per metre and per inch.
const PER_METRE: f32 = 0.0254 / 96.0;

fn png(data: &[u8]) -> Option<(u32, u32, f32)> {
    let (width, height) = (be32(data, 16)?, be32(data, 20)?);
    let (mut at, mut density) = (8, 1.0);
    while let (Some(length), Some(kind)) = (be32(data, at), data.get(at + 4..at + 8)) {
        match kind {
            b"pHYs" if data.get(at + 16) == Some(&1) => density = be32(data, at + 8)? as f32 * PER_METRE,
            b"IDAT" => break,
            _ => {}
        }
        at = at.checked_add(length as usize)?.checked_add(12)?;
    }
    Some((width, height, density))
}

fn jpeg(data: &[u8]) -> Option<(u32, u32, f32)> {
    let (mut at, mut density) = (2, 1.0);
    loop {
        if *data.get(at)? != 0xFF {
            return None;
        }
        let marker = *data.get(at + 1)?;
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let length = be16(data, at + 2)? as usize;
        match marker {
            0xE0 if data.get(at + 4..at + 8) == Some(b"JFIF") => {
                let per = be16(data, at + 12)? as f32;
                match data.get(at + 11)? {
                    1 if per > 1.0 => density = per / 96.0,
                    2 if per > 1.0 => density = per * 100.0 * PER_METRE,
                    _ => {}
                }
            }
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Some((be16(data, at + 7)?, be16(data, at + 5)?, density));
            }
            _ => {}
        }
        at += 2 + length;
    }
}

fn bmp(data: &[u8]) -> Option<(u32, u32, f32)> {
    if le32(data, 14)? < 40 {
        return Some((le16(data, 18)?, le16(data, 20)?, 1.0));
    }
    let size = |at| le32(data, at).map(|size| (size as i32).unsigned_abs());
    let density = le32(data, 38).filter(|d| *d > 0).map_or(1.0, |d| d as f32 * PER_METRE);
    Some((size(18)?, size(22)?, density))
}

fn webp(data: &[u8]) -> Option<(u32, u32, f32)> {
    let size = |at: usize| Some(le16(data, at)? | u32::from(*data.get(at + 2)?) << 16);
    let (width, height) = match data.get(12..16)? {
        b"VP8 " => (le16(data, 26)? & 0x3FFF, le16(data, 28)? & 0x3FFF),
        b"VP8L" => {
            let bits = le32(data, 21)?;
            ((bits & 0x3FFF) + 1, (bits >> 14 & 0x3FFF) + 1)
        }
        b"VP8X" => (size(24)? + 1, size(27)? + 1),
        _ => return None,
    };
    Some((width, height, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_opc::testing::Zip;

    fn png_head(width: u32, height: u32) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        data.extend([width.to_be_bytes(), height.to_be_bytes()].concat());
        data.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        data.extend(b"\0\0\0\x09pHYs");
        data.extend([7559u32.to_be_bytes(), 7559u32.to_be_bytes()].concat()); // 192 per inch
        data.extend([1, 0, 0, 0, 0]);
        data
    }

    #[test]
    fn reads_kind_and_size() {
        let info = probe(&png_head(300, 200));
        assert_eq!((info.kind, info.width, info.height), (PictureKind::Png, 300, 200));
        assert!((info.density - 2.0).abs() < 0.01);
        let jpeg = [
            &[0xFF, 0xD8, 0xFF, 0xE0, 0, 16][..],
            b"JFIF\0\x01\x01\x01\0\x48\0\x48\0\0",
            &[0xFF, 0xC2, 0, 11, 8, 0, 100, 1, 0, 1, 1, 0x11, 0],
        ];
        let info = probe(&jpeg.concat());
        assert_eq!((info.kind, info.width, info.height, info.density), (PictureKind::Jpeg, 256, 100, 0.75));
        assert_eq!(probe(b"GIF89a\x0a\0\x05\0").width, 10);
        assert_eq!(probe(b"\xEF\xBB\xBF <?xml version='1.0'?><svg>").kind, PictureKind::Svg);
        let mut emf = vec![0; 88];
        emf[0] = 1;
        emf[40..44].copy_from_slice(b" EMF");
        assert_eq!(probe(&emf).kind, PictureKind::Emf);
        assert_eq!(probe(&[0xD7, 0xCD, 0xC6, 0x9A, 0]).kind, PictureKind::Wmf);
        assert_eq!(probe(b"").kind, PictureKind::Unknown);
    }

    #[test]
    fn cut_off_pictures_do_no_harm() {
        let mut random = uniview_opc::testing::Random(11);
        let heads = [png_head(3, 4), [&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16][..], &[9; 40]].concat(), b"RIFF0000WEBPVP8X0000".to_vec(), b"BM000000".to_vec()];
        for _ in 0..4000 {
            for head in &heads {
                probe(&random.damaged(head));
            }
        }
    }

    #[test]
    fn numbers_pictures_and_hands_them_out() {
        let png = png_head(3, 4);
        let package = Package::open(Zip::default().deflated("a.png", &png).stored("b.bin", b"?").finish()).unwrap();
        let media = Media::default();
        let (a, b) = (media.part("a.png"), media.part("b.bin"));
        assert_ne!(a, b);
        assert_eq!(media.part("a.png"), a);
        assert_eq!(media.info(&package, "a.png").height, 4);
        assert_eq!(media.file(Some(&package), a).unwrap().bytes, png);
        let c = media.bytes(png);
        assert_eq!(media.file(None, c).unwrap().mime, "image/png");
        assert!(media.file(Some(&package), b).is_none());
        assert!(media.file(Some(&package), 99).is_none());
    }
}
