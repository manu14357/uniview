//! One image of the file: what its tags say, and its strips or tiles unpacked.

use crate::fax::{self, Method};
use crate::file::{tag, Directory, Tiff};
use crate::{jpeg, lzw, packbits};

/// Larger sides than any scanner or plotter makes.
const MAX_SIDE: usize = 1 << 20;
/// Most bytes one strip or tile may unpack to.
const MAX_BLOCK: usize = 1 << 30;
const MAX_BLOCKS: usize = 1 << 22;
const MAX_SAMPLES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    Unsigned,
    Signed,
    Float,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Color {
    Gray {
        /// 0 is white.
        inverted: bool,
    },
    Rgb,
    /// Colours by number, as RGB.
    Palette(Vec<[u8; 3]>),
    /// Ink, with or without black.
    Cmyk,
    YCbCr(YCbCr),
    Lab {
        /// a and b are signed, not offset by half.
        signed: bool,
    },
}

impl Color {
    /// Samples it takes of the ones a pixel has.
    fn samples(&self, all: usize) -> usize {
        match self {
            Color::Gray { .. } | Color::Palette(_) => 1,
            Color::Cmyk => all.min(4),
            _ => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct YCbCr {
    /// Parts of red, green and blue in Y.
    pub coefficients: [f32; 3],
    /// The values of black and white of each sample.
    pub range: [f32; 6],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Alpha {
    /// The colours are multiplied with it already.
    Associated,
    Unassociated,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Packing {
    None,
    Fax(Method),
    Lzw,
    OldJpeg,
    Jpeg,
    Deflate,
    PackBits,
    Thunder,
    Unknown(u16),
}

pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Bits of one sample.
    pub bits: usize,
    /// Samples of one pixel, with those that are no colours.
    pub samples: usize,
    pub format: Format,
    pub color: Color,
    /// The sample with the opacity, and its kind.
    pub alpha: Option<(usize, Alpha)>,
    /// Each sample has strips or tiles of its own.
    pub planar: bool,
    /// Strips are tiles of the full width.
    pub block_width: usize,
    pub block_height: usize,
    pub across: usize,
    pub down: usize,
    /// How the image is turned, 1 to 8 as in Exif.
    pub orientation: usize,
    /// Width of a pixel by its height, where it is not square.
    pub aspect: f64,
    /// Pixels per inch, when known.
    pub resolution: Option<f64>,
    /// The values that are black and white, when the file says so.
    pub range: Option<(f64, f64)>,
    /// The value of pixels without data, in maps.
    pub no_data: Option<f64>,
    directory: Directory,
    packing: Packing,
    predictor: usize,
    reversed: bool,
    tiled: bool,
    /// Pixels that share one colour difference, across and down.
    subsampling: (usize, usize),
    offsets: Vec<u64>,
    sizes: Vec<u64>,
    /// Whether this image is the whole page, or a small version or mask of one.
    pub role: Role,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    Page,
    Smaller,
    Mask,
}

/// An unpacked strip or tile.
#[derive(Default)]
pub struct Block {
    pub data: Vec<u8>,
    pub row_bytes: usize,
    /// Rows that are there; fewer than the image says when the file is damaged.
    pub rows: usize,
    /// The samples are 8-bit RGB, whatever the image says.
    pub is_rgb: bool,
    /// Less than expected could be read.
    pub damaged: bool,
}

impl Image {
    /// Read the tags. `None` for a directory that has no image.
    pub fn read(tiff: &Tiff, directory: Directory) -> Option<Image> {
        let number = |tag| directory.number(tiff, tag);
        let width = number(tag::WIDTH).filter(|&side| (1..=MAX_SIDE).contains(&side))?;
        let height = number(tag::HEIGHT).filter(|&side| (1..=MAX_SIDE).contains(&side))?;
        let all_bits = directory.numbers(tiff, tag::BITS, MAX_SAMPLES);
        let samples = number(tag::SAMPLES).unwrap_or(all_bits.len()).clamp(1, MAX_SAMPLES);
        let packing = number(tag::COMPRESSION).unwrap_or(1);
        let is_jpeg = matches!(packing, 6 | 7);
        let bits = match all_bits.first() {
            Some(&bits @ 1..=64) if !is_jpeg => bits as usize,
            None if !is_jpeg => 1,
            _ => 8,
        };
        let options = number(tag::FAX3_OPTIONS).unwrap_or(0);
        let packing = match packing {
            0 | 1 => Packing::None,
            2 => Packing::Fax(Method::Plain { word_aligned: false }),
            3 => Packing::Fax(Method::Group3 { mixed: options & 1 != 0 }),
            4 => Packing::Fax(Method::Group4),
            5 => Packing::Lzw,
            6 => Packing::OldJpeg,
            7 => Packing::Jpeg,
            8 | 32946 => Packing::Deflate,
            32771 => Packing::Fax(Method::Plain { word_aligned: true }),
            32773 => Packing::PackBits,
            32809 => Packing::Thunder,
            other => Packing::Unknown(other as u16),
        };
        let photometric = number(tag::PHOTOMETRIC);
        let is_float = number(tag::SAMPLE_FORMAT) == Some(3);
        let color = match photometric {
            Some(2) if samples >= 3 => Color::Rgb,
            Some(3) if directory.has(tag::COLOR_MAP) && bits <= 16 && !is_float => Color::Palette(palette(tiff, &directory, bits)),
            Some(5) if samples >= 3 => Color::Cmyk,
            Some(6) if samples >= 3 => Color::YCbCr(ycbcr(tiff, &directory)),
            Some(8..=10) if samples >= 3 => Color::Lab { signed: photometric == Some(8) },
            None if samples >= 3 => Color::Rgb,
            Some(0 | 5) => Color::Gray { inverted: true },
            None => Color::Gray { inverted: matches!(packing, Packing::Fax(_)) },
            _ => Color::Gray { inverted: false },
        };
        // The extra samples are the last ones. One of CMYK may be its fourth.
        let extra = directory.numbers(tiff, tag::EXTRA_SAMPLES, MAX_SAMPLES);
        let first_extra = samples.saturating_sub(extra.len()).max(color.samples(samples).min(3));
        let alpha = (first_extra..samples).zip(extra).find_map(|(sample, kind)| match kind {
            1 => Some((sample, Alpha::Associated)),
            2 => Some((sample, Alpha::Unassociated)),
            _ => None,
        });
        let side = |tag| number(tag).filter(|&side| (1..=MAX_SIDE).contains(&side));
        let tile = side(tag::TILE_WIDTH).zip(side(tag::TILE_HEIGHT).or(side(tag::TILE_WIDTH)));
        // The first programs with tiles kept their places in the tags for strips.
        let tile = tile.filter(|tile| {
            let count = width.div_ceil(tile.0) * height.div_ceil(tile.1);
            directory.has(tag::TILE_OFFSETS) || directory.numbers(tiff, tag::STRIP_OFFSETS, MAX_BLOCKS).len() == count
        });
        let tiled = tile.is_some();
        let (block_width, block_height) =
            tile.unwrap_or((width, number(tag::ROWS_PER_STRIP).filter(|&rows| rows > 0).unwrap_or(height).min(height)));
        let (across, down) = (width.div_ceil(block_width), height.div_ceil(block_height));
        let planar = number(tag::PLANAR) == Some(2) && samples > 1;
        let blocks = across.checked_mul(down)?.checked_mul(if planar { samples } else { 1 })?;
        if blocks > MAX_BLOCKS {
            return None;
        }
        let (offsets, sizes) =
            if directory.has(tag::TILE_OFFSETS) { (tag::TILE_OFFSETS, tag::TILE_SIZES) } else { (tag::STRIP_OFFSETS, tag::STRIP_SIZES) };
        let resolution = |tag| directory.floats(tiff, tag, 1).first().copied().filter(|r| r.is_finite() && *r > 0.0);
        let unit = match number(296) {
            Some(1) => None,
            Some(3) => Some(2.54),
            _ => Some(1.0),
        };
        let (per_x, per_y) = (resolution(tag::X_RESOLUTION), resolution(tag::Y_RESOLUTION));
        let aspect = per_x.zip(per_y).map_or(1.0, |(x, y)| y / x);
        let limit = |tag| directory.floats(tiff, tag, 1).first().copied();
        let range = match (limit(tag::SMALLEST), limit(tag::LARGEST)) {
            (Some(low), Some(high)) if low < high => Some((low, high)),
            _ => limit(tag::MAX_VALUE).filter(|&high| bits == 16 && samples == 1 && (256.0..65535.0).contains(&high)).map(|high| (0.0, high)),
        };
        let subsampling = directory.numbers(tiff, tag::YCBCR_SUBSAMPLING, 2);
        Some(Image {
            width,
            height,
            bits,
            samples,
            format: match number(tag::SAMPLE_FORMAT) {
                Some(2) => Format::Signed,
                Some(3) if matches!(bits, 16 | 24 | 32 | 64) => Format::Float,
                _ => Format::Unsigned,
            },
            alpha,
            planar,
            block_width,
            block_height,
            across,
            down,
            orientation: number(tag::ORIENTATION).filter(|side| (1..=8).contains(side)).unwrap_or(1),
            aspect: if (0.2..5.0).contains(&aspect) && (aspect - 1.0).abs() > 0.01 { aspect } else { 1.0 },
            resolution: per_x.zip(unit).map(|(x, unit)| x * unit).filter(|dpi| *dpi >= 10.0),
            range,
            no_data: directory.text(tiff, tag::NO_DATA).parse().ok(),
            packing,
            predictor: number(tag::PREDICTOR).unwrap_or(1),
            reversed: number(tag::FILL_ORDER) == Some(2) && !is_jpeg,
            subsampling: match (&color, &subsampling[..]) {
                (Color::YCbCr(_), [across @ 1..=4, down @ 1..=4]) => (*across as usize, *down as usize),
                (Color::YCbCr(_), _) => (2, 2),
                _ => (1, 1),
            },
            tiled,
            offsets: directory.numbers(tiff, offsets, blocks),
            sizes: directory.numbers(tiff, sizes, blocks),
            color,
            role: match number(tag::SUBFILE_TYPE) {
                Some(kind) if kind & 4 != 0 => Role::Mask,
                Some(kind) if kind & 1 != 0 => Role::Smaller,
                _ => Role::Page,
            },
            directory,
        })
    }

    /// Say why the image cannot be shown, before any of it is unpacked.
    pub fn check(&self, tiff: &Tiff) -> Result<(), String> {
        if let Packing::Unknown(number) = self.packing {
            let name = match number {
                34712 | 33003 | 33005 => "JPEG 2000",
                34676 | 34677 => "SGI LogLuv",
                34887 => "LERC",
                34925 => "LZMA",
                50000 => "Zstandard",
                50001 => "WebP",
                50002 | 52546 => "JPEG XL",
                _ => return Err(format!("[unsupported] This TIFF image is compressed in a way UniView cannot read ({number}).")),
            };
            return Err(format!("[unsupported] This TIFF image is compressed with {name}, which UniView cannot read."));
        }
        let bits = self.directory.numbers(tiff, tag::BITS, MAX_SAMPLES);
        if bits.windows(2).any(|pair| pair[0] != pair[1]) {
            return Err("[unsupported] This TIFF image has samples of different sizes, which UniView cannot show.".into());
        }
        if matches!(self.directory.number(tiff, tag::SAMPLE_FORMAT), Some(5 | 6)) {
            return Err("[unsupported] This TIFF image has complex numbers, which UniView cannot show.".into());
        }
        if self.offsets.is_empty() && !self.directory.has(tag::OLD_JPEG_STREAM) {
            return Err(crate::DAMAGED.into());
        }
        Ok(())
    }

    /// Samples of a pixel that make its colour.
    pub fn color_samples(&self) -> usize {
        self.color.samples(self.samples).min(self.alpha.map_or(usize::MAX, |(sample, _)| sample))
    }

    /// Samples of a pixel within one block.
    pub fn block_samples(&self) -> usize {
        if self.planar {
            1
        } else {
            self.samples
        }
    }

    /// Unpack one strip or tile.
    pub fn block(&self, tiff: &Tiff, number: usize) -> Block {
        let row_bits = self.block_width * self.block_samples() * self.bits;
        let row_bytes = row_bits.div_ceil(8);
        let first_row = number / self.across % self.down * self.block_height;
        let rows = if self.tiled { self.block_height } else { self.block_height.min(self.height - first_row) };
        let shared = self.subsampling != (1, 1) && !self.planar && self.bits == 8;
        let (group_bytes, groups) = (
            self.block_width.div_ceil(self.subsampling.0) * (self.subsampling.0 * self.subsampling.1 + 2),
            rows.div_ceil(self.subsampling.1),
        );
        let size = if shared { group_bytes * groups } else { row_bytes.saturating_mul(rows) };
        if size > MAX_BLOCK {
            return Block { damaged: true, ..Block::default() };
        }
        let packed = self.packed(tiff, number, size);
        let mut data = match self.packing {
            Packing::None => packed.get(..size.min(packed.len())).unwrap_or(&[]).to_vec(),
            Packing::Lzw => lzw::decode(&packed, size),
            Packing::PackBits => packbits::decode(&packed, size),
            Packing::Thunder => packbits::decode_thunder(&packed, self.block_width, rows),
            Packing::Deflate => inflate(&packed, size),
            Packing::Fax(method) => fax::decode(&packed, method, self.block_width, rows),
            Packing::Jpeg => {
                let tables = self.directory.bytes(tiff, tag::JPEG_TABLES);
                return self.jpeg_block(&jpeg::with_tables(tables, &packed), rows);
            }
            Packing::OldJpeg => return self.old_jpeg_block(tiff, &packed, number, rows),
            Packing::Unknown(_) => Vec::new(),
        };
        let damaged = data.len() < size;
        if shared {
            data = self.spread(&data, group_bytes, rows);
        } else {
            self.undo_prediction(&mut data, row_bytes, tiff.big_endian);
        }
        Block { rows: (data.len() / row_bytes).min(rows), data, row_bytes, is_rgb: false, damaged }
    }

    /// The bytes of a block as they are in the file.
    fn packed<'a>(&self, tiff: &'a Tiff, number: usize, size: usize) -> std::borrow::Cow<'a, [u8]> {
        let Some(&at) = self.offsets.get(number) else { return (&[][..]).into() };
        // Some programs forget the sizes, or write zeros.
        let size = match self.sizes.get(number) {
            Some(&size) if size > 0 => size as usize,
            _ if self.packing == Packing::None => size,
            _ => {
                let next = self.offsets.iter().copied().filter(|&other| other > at).min();
                next.map_or(usize::MAX, |next| (next - at) as usize)
            }
        };
        let bytes = tiff.bytes(at as usize, size);
        if self.reversed {
            bytes.iter().map(|byte| byte.reverse_bits()).collect::<Vec<u8>>().into()
        } else {
            bytes.into()
        }
    }

    fn jpeg_block(&self, stream: &[u8], rows: usize) -> Block {
        let convert = matches!(self.color, Color::YCbCr(_));
        let Some(picture) = jpeg::decode(stream, convert) else { return Block { damaged: true, ..Block::default() } };
        if picture.samples != self.block_samples() || picture.width < self.block_width.min(self.width) {
            return Block { damaged: true, ..Block::default() };
        }
        Block {
            row_bytes: picture.width * picture.samples,
            rows: picture.height.min(rows),
            is_rgb: convert,
            damaged: picture.height < rows.min(self.height),
            data: picture.data,
        }
    }

    fn old_jpeg_block(&self, tiff: &Tiff, packed: &[u8], number: usize, rows: usize) -> Block {
        let samples = if self.planar { 1 } else { self.samples };
        match jpeg::old(tiff, &self.directory, self.block_width, samples) {
            jpeg::Old::Strips(header) => self.jpeg_block(&header.stream(packed, rows), rows),
            jpeg::Old::Whole(stream) => {
                // Every block is a piece of the one picture. Files of this kind have
                // one or a few strips, so decoding it for each is no loss.
                let convert = matches!(self.color, Color::YCbCr(_));
                let Some(mut picture) = jpeg::decode(&stream, convert).filter(|p| p.samples == self.samples) else {
                    return Block { damaged: true, ..Block::default() };
                };
                let row_bytes = picture.width * picture.samples;
                let first = number / self.across * self.block_height * row_bytes;
                let left = number % self.across * self.block_width * picture.samples;
                picture.data.drain(..(first + left).min(picture.data.len()));
                let there = (picture.data.len() + left) / row_bytes;
                Block { rows: there.min(rows), data: picture.data, row_bytes, is_rgb: convert, damaged: there < rows.min(self.height) }
            }
        }
    }

    /// Give every pixel its own copy of the colour differences it shares.
    fn spread(&self, data: &[u8], group_bytes: usize, rows: usize) -> Vec<u8> {
        let (across, down) = self.subsampling;
        let unit = across * down + 2;
        let mut out = vec![0; (data.len() / group_bytes * down).min(rows) * self.block_width * 3];
        for (y, row) in out.chunks_exact_mut(self.block_width * 3).enumerate() {
            let group = &data[y / down * group_bytes..][..group_bytes];
            for (x, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let unit = &group[x / across * unit..][..unit];
                pixel.copy_from_slice(&[unit[y % down * across + x % across], unit[across * down], unit[across * down + 1]]);
            }
        }
        out
    }

    /// Rows may be stored as differences between neighbours.
    fn undo_prediction(&self, data: &mut [u8], row_bytes: usize, big_endian: bool) {
        let (samples, bits) = (self.block_samples(), self.bits);
        let size = bits / 8;
        match self.predictor {
            2 if bits == 8 && samples == 3 => {
                for row in data.chunks_mut(row_bytes) {
                    let mut sum = [0u8; 3];
                    for pixel in row.as_chunks_mut::<3>().0 {
                        sum = [0, 1, 2].map(|i| pixel[i].wrapping_add(sum[i]));
                        *pixel = sum;
                    }
                }
            }
            2 if bits == 8 => {
                for row in data.chunks_mut(row_bytes) {
                    for i in samples..row.len() {
                        row[i] = row[i].wrapping_add(row[i - samples]);
                    }
                }
            }
            2 if bits.is_multiple_of(8) => {
                for row in data.chunks_exact_mut(row_bytes) {
                    for at in (samples * size..row.len()).step_by(size) {
                        let before = crate::file::number(&row[at - samples * size..][..size], big_endian);
                        let value = crate::file::number(&row[at..][..size], big_endian).wrapping_add(before);
                        write_number(&mut row[at..][..size], value, big_endian);
                    }
                }
            }
            2 => {
                for row in data.chunks_exact_mut(row_bytes) {
                    let mut last = vec![0u32; samples];
                    for i in 0..self.block_width * samples {
                        let value = read_bits(row, i * bits, bits).wrapping_add(last[i % samples]) & ((1 << bits) - 1);
                        write_bits(row, i * bits, bits, value);
                        last[i % samples] = value;
                    }
                }
            }
            // Numbers with a point: first the highest bytes of all, then the next ones.
            3 if size > 1 => {
                let mut sorted = vec![0; row_bytes];
                for row in data.chunks_exact_mut(row_bytes) {
                    for i in samples..row.len() {
                        row[i] = row[i].wrapping_add(row[i - samples]);
                    }
                    let count = row_bytes / size;
                    for (i, value) in sorted.chunks_exact_mut(size).enumerate() {
                        for byte in 0..size {
                            value[if big_endian { byte } else { size - 1 - byte }] = row[byte * count + i];
                        }
                    }
                    row.copy_from_slice(&sorted);
                }
            }
            _ => {}
        }
    }
}

/// Up to 16 bits at a place in a row, the highest first.
pub fn read_bits(row: &[u8], at: usize, bits: usize) -> u32 {
    let byte = |i: usize| row.get(at / 8 + i).copied().unwrap_or(0) as u32;
    (byte(0) << 16 | byte(1) << 8 | byte(2)) >> (24 - at % 8 - bits) & ((1 << bits) - 1)
}

fn write_bits(row: &mut [u8], at: usize, bits: usize, value: u32) {
    let shift = 24 - at % 8 - bits;
    let (mask, value) = (((1u32 << bits) - 1) << shift, value << shift);
    for i in 0..3 {
        if let Some(byte) = row.get_mut(at / 8 + i) {
            *byte = *byte & !(mask >> (16 - 8 * i)) as u8 | (value >> (16 - 8 * i)) as u8;
        }
    }
}

fn write_number(out: &mut [u8], value: u64, big_endian: bool) {
    let size = out.len();
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = (value >> (8 * if big_endian { size - 1 - i } else { i })) as u8;
    }
}

/// Unpack Deflate, with or without its header; keeps what came before an error.
fn inflate(packed: &[u8], size: usize) -> Vec<u8> {
    use miniz_oxide::inflate::core::inflate_flags::{
        TINFL_FLAG_IGNORE_ADLER32, TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    };
    use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
    use miniz_oxide::inflate::TINFLStatus;
    for header in [TINFL_FLAG_PARSE_ZLIB_HEADER, 0] {
        let flags = header | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF | TINFL_FLAG_IGNORE_ADLER32;
        let mut state = DecompressorOxide::new();
        // Grows with what comes out, as the size may be no more than a claim.
        let mut out = vec![0; size.min(packed.len().saturating_mul(4).max(1 << 16))];
        let (mut read, mut written) = (0, 0);
        loop {
            let (status, taken, given) = decompress(&mut state, &packed[read..], &mut out, written, flags);
            (read, written) = (read + taken, written + given);
            if status != TINFLStatus::HasMoreOutput || out.len() >= size {
                break;
            }
            out.resize(size.min(out.len() * 4), 0);
        }
        if written > 0 {
            out.truncate(written);
            return out;
        }
    }
    Vec::new()
}

fn palette(tiff: &Tiff, directory: &Directory, bits: usize) -> Vec<[u8; 3]> {
    let count = 1 << bits;
    let values = directory.numbers(tiff, tag::COLOR_MAP, 3 * count);
    let count = values.len() / 3; // some files have fewer colours than there are numbers
    // The values have 16 bits, but some programs wrote 8.
    let shift = if values.iter().all(|&value| value < 256) { 0 } else { 8 };
    (0..count).map(|i| [i, count + i, 2 * count + i].map(|at| (values[at] >> shift) as u8)).collect()
}

fn ycbcr(tiff: &Tiff, directory: &Directory) -> YCbCr {
    let floats = |tag, most| -> Vec<f32> {
        directory.floats(tiff, tag, most).iter().map(|&value| value as f32).filter(|value| value.is_finite()).collect()
    };
    let coefficients = floats(tag::YCBCR_COEFFICIENTS, 3).try_into().ok().filter(|c: &[f32; 3]| c.iter().all(|&c| c > 0.0));
    let range = floats(tag::REFERENCE_BLACK_WHITE, 6).try_into().ok().filter(|r: &[f32; 6]| r[0] < r[1] && r[2] < r[3] && r[4] < r[5]);
    YCbCr {
        coefficients: coefficients.unwrap_or([0.299, 0.587, 0.114]),
        range: range.unwrap_or([0.0, 255.0, 128.0, 255.0, 128.0, 255.0]),
    }
}
