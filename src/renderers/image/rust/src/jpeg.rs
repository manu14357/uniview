//! JPEG inside TIFF: the way it is done now (a JPEG stream per strip, with
//! shared tables), and the old way, of which every scanner had its own.

use std::borrow::Cow;

use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::file::{tag, Directory, Tiff};

/// A decoded stream, 8 bits a sample.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub samples: usize,
    pub data: Vec<u8>,
}

/// Decode a stream. `convert` turns YCbCr into RGB; without, the samples stay as
/// they are stored, whatever the stream says about their colours.
pub fn decode(stream: &[u8], convert: bool) -> Option<Picture> {
    let options = DecoderOptions::default().set_max_width(65535).set_max_height(65535).set_strict_mode(false);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(stream), options);
    decoder.decode_headers().ok()?;
    let stored = decoder.input_colorspace()?;
    let wanted = match stored {
        ColorSpace::YCbCr if convert => ColorSpace::RGB,
        ColorSpace::YCCK => ColorSpace::CMYK,
        _ => stored,
    };
    decoder.set_options(options.jpeg_set_out_colorspace(wanted));
    let data = decoder.decode().ok()?;
    let (width, height) = decoder.dimensions()?;
    let samples = wanted.num_components();
    (width > 0 && data.len() >= width * height * samples).then_some(Picture { width, height, samples, data })
}

/// Put the tables all strips share in front of the stream of one.
pub fn with_tables(tables: &[u8], stream: &[u8]) -> Vec<u8> {
    match (tables.strip_suffix(&[0xff, 0xd9]).unwrap_or(tables), stream.strip_prefix(&[0xff, 0xd8])) {
        (tables @ [0xff, 0xd8, _, ..], Some(rest)) => [tables, rest].concat(),
        _ => stream.to_vec(),
    }
}

/// A segment of a stream: its marker, and its bytes with the marker.
type Segment<'a> = (u8, &'a [u8]);

/// The segments of a stream's header up to its first scan, and that scan.
fn segments(stream: &[u8]) -> (Vec<Segment<'_>>, Option<&[u8]>) {
    let mut found = Vec::new();
    let mut at = 2;
    while let Some(&[0xff, marker, high, low]) = stream.get(at..at + 4) {
        if marker == 0xff {
            at += 1; // filling
            continue;
        }
        let end = at + 2 + u16::from_be_bytes([high, low]) as usize;
        let Some(segment) = stream.get(at..end) else { break };
        found.push((marker, segment));
        at = end;
        if marker == 0xda {
            return (found, stream.get(end..).filter(|scan| scan.len() > 2));
        }
    }
    (found, None)
}

fn segment(out: &mut Vec<u8>, marker: u8, content: &[u8]) {
    out.extend([0xff, marker]);
    out.extend((content.len() as u16 + 2).to_be_bytes());
    out.extend_from_slice(content);
}

/// How the old way stored an image.
pub enum Old {
    /// One stream with the whole image.
    Whole(Vec<u8>),
    /// A header that fits each strip once the height in it is right.
    Strips(Header),
}

pub struct Header {
    /// Tables and frame; the frame is last.
    start: Vec<u8>,
    /// Where the height of the frame is in `start`.
    height_at: usize,
    scan: Vec<u8>,
}

impl Header {
    /// The complete stream of a strip.
    pub fn stream(&self, strip: &[u8], height: usize) -> Vec<u8> {
        if strip.starts_with(&[0xff, 0xd8]) {
            return strip.to_vec();
        }
        let mut out = self.start.clone();
        if let Some(place) = out.get_mut(self.height_at..self.height_at + 2) {
            place.copy_from_slice(&(height as u16).to_be_bytes());
        }
        // Some strips bring the start of their scan with them.
        if !strip.starts_with(&[0xff, 0xda]) {
            out.extend_from_slice(&self.scan);
        }
        out.extend_from_slice(strip);
        out.extend([0xff, 0xd9]);
        out
    }
}

/// The tables of a tag, each with its number, and the number each sample uses:
/// samples may share one by having the same offset.
fn tables(tiff: &Tiff, directory: &Directory, tag: u16) -> (Vec<(u8, u64)>, impl Fn(usize) -> u8) {
    let offsets = directory.numbers(tiff, tag, 4);
    let number = |at: u64| offsets.iter().position(|&other| other == at).unwrap_or(0) as u8;
    let of_sample: Vec<u8> = offsets.iter().map(|&at| number(at)).collect();
    let mut tables: Vec<(u8, u64)> = offsets.iter().map(|&at| (number(at), at)).collect();
    tables.dedup_by_key(|table| table.0);
    (tables, move |sample| of_sample.get(sample).copied().unwrap_or(u8::from(sample > 0 && of_sample.is_empty())))
}

/// Find out how an image of the old compression 6 is stored.
pub fn old(tiff: &Tiff, directory: &Directory, width: usize, samples: usize) -> Old {
    let stream = directory.numbers(tiff, tag::OLD_JPEG_STREAM, 1).first().map_or_else(Cow::default, |&at| {
        let size = directory.number(tiff, tag::OLD_JPEG_STREAM_SIZE).filter(|&size| size > 0);
        tiff.bytes(at, size.unwrap_or(usize::MAX))
    });
    let (parts, scan) = if stream.starts_with(&[0xff, 0xd8]) { segments(&stream) } else { (Vec::new(), None) };
    if scan.is_some() && parts.iter().any(|(marker, _)| matches!(marker, 0xc0..=0xc2)) {
        return Old::Whole(stream.to_vec());
    }

    let (quantization, quantization_of) = tables(tiff, directory, tag::OLD_JPEG_QUANTIZATION);
    let (dc, dc_of) = tables(tiff, directory, tag::OLD_JPEG_DC);
    let (ac, ac_of) = tables(tiff, directory, tag::OLD_JPEG_AC);
    let mut start = vec![0xff, 0xd8];
    let is_frame = |marker: u8| matches!(marker, 0xc0..=0xc3);
    for (_, part) in parts.iter().filter(|(marker, _)| matches!(marker, 0xdb | 0xc4 | 0xdd)) {
        start.extend_from_slice(part);
    }
    if parts.is_empty() {
        // Tables without a header, each at an offset of its own.
        for (id, at) in quantization {
            segment(&mut start, 0xdb, &[&[id], &tiff.bytes(at, 64)[..]].concat());
        }
        for (class, tables) in [(0x00, dc), (0x10, ac)] {
            for (id, at) in tables {
                let count: usize = tiff.bytes(at, 16).iter().map(|&count| count as usize).sum();
                segment(&mut start, 0xc4, &[&[class | id], &tiff.bytes(at, 16 + count)[..]].concat());
            }
        }
        if let Some(every) = directory.number(tiff, tag::OLD_JPEG_RESTART).filter(|&every| every > 0) {
            segment(&mut start, 0xdd, &(every as u16).to_be_bytes());
        }
    }
    let height_at;
    if let Some((_, frame)) = parts.iter().find(|(marker, _)| is_frame(*marker)) {
        height_at = start.len() + 5;
        start.extend_from_slice(frame);
    } else {
        height_at = start.len() + 5;
        let fine = directory.numbers(tiff, tag::YCBCR_SUBSAMPLING, 2);
        let (across, down) = match fine[..] {
            _ if samples == 1 => (1, 1),
            [across @ 1..=4, down @ 1..=4] => (across as u8, down as u8),
            _ => (2, 2),
        };
        let mut frame = vec![8, 0, 0, (width >> 8) as u8, width as u8, samples as u8];
        for i in 0..samples {
            let factors = if i == 0 { across << 4 | down } else { 0x11 };
            frame.extend([i as u8 + 1, factors, quantization_of(i)]);
        }
        segment(&mut start, 0xc0, &frame);
    }
    let scan = match parts.iter().find(|(marker, _)| *marker == 0xda) {
        Some((_, scan)) => scan.to_vec(),
        None => {
            let mut content = vec![samples as u8];
            for i in 0..samples {
                content.extend([i as u8 + 1, dc_of(i) << 4 | ac_of(i)]);
            }
            content.extend([0, 63, 0]);
            let mut scan = Vec::new();
            segment(&mut scan, 0xda, &content);
            scan
        }
    };
    Old::Strips(Header { start, height_at, scan })
}
