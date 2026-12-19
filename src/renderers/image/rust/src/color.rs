//! From the samples of a row to red, green, blue and opacity, 8 bits each.

use crate::file::{number, Tiff};
use crate::image::{read_bits, Alpha, Block, Color, Format, Image, YCbCr};

/// Which values are black and white, for samples that do not say it by their size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub low: f64,
    pub high: f64,
}

/// The value of a sample of whole bytes.
pub fn value(image: &Image, big_endian: bool, row: &[u8], index: usize) -> f64 {
    let size = image.bits / 8;
    let bits = number(row.get(index * size..(index + 1) * size).unwrap_or(&[]), big_endian);
    match (image.format, image.bits) {
        (Format::Signed, count) => ((bits << (64 - count)) as i64 >> (64 - count)) as f64,
        (Format::Unsigned, _) => bits as f64,
        (Format::Float, 16) => small_float(bits, 5, 10),
        (Format::Float, 24) => small_float(bits, 7, 16),
        (Format::Float, 32) => f32::from_bits(bits as u32) as f64,
        (Format::Float, _) => f64::from_bits(bits),
    }
}

/// A number with fewer bits than the processor's own.
fn small_float(bits: u64, exponent_bits: u32, fraction_bits: u32) -> f64 {
    let fraction = (bits & ((1 << fraction_bits) - 1)) as f64 / (1u64 << fraction_bits) as f64;
    let exponent = (bits >> fraction_bits & ((1 << exponent_bits) - 1)) as i32;
    let bias = (1 << (exponent_bits - 1)) - 1;
    let sign = if bits >> (fraction_bits + exponent_bits) & 1 == 1 { -1.0 } else { 1.0 };
    let size = match exponent {
        0 => fraction * 2f64.powi(1 - bias),
        _ if exponent == (1 << exponent_bits) - 1 => f64::NAN,
        _ => (1.0 + fraction) * 2f64.powi(exponent - bias),
    };
    sign * size
}

/// Whether the samples need [`Levels`]: they are not simply 0 to the most their bits can be.
pub fn needs_levels(image: &Image) -> bool {
    let is_lab = matches!(image.color, Color::Lab { .. });
    matches!(image.bits, 8 | 16 | 24 | 32 | 64) && !is_lab && (image.format != Format::Unsigned || image.bits > 16)
}

/// Turns the rows of an image's blocks into pixels.
pub struct RowReader<'a> {
    image: &'a Image,
    big_endian: bool,
    levels: Option<Levels>,
    /// The samples of a pixel that count: its colours, then its opacity.
    taken: Vec<usize>,
    samples: Vec<u8>,
}

impl<'a> RowReader<'a> {
    pub fn new(image: &'a Image, tiff: &'a Tiff, levels: Option<Levels>) -> Self {
        let colors = image.color_samples();
        let taken = (0..colors).chain(image.alpha.map(|(sample, _)| sample)).collect();
        RowReader { image, big_endian: tiff.big_endian, levels, taken, samples: Vec::new() }
    }

    /// Write the pixels of row `y` of a block, starting with pixel `from`.
    /// `planes` are the parts of the block: one, or one for every sample.
    /// Rows that are missing in a damaged file stay transparent.
    pub fn read(&mut self, planes: &[&Block], y: usize, from: usize, out: &mut [u8]) {
        out.fill(0);
        if planes.is_empty() || planes.iter().any(|block| y >= block.rows) {
            return;
        }
        if planes[0].is_rgb {
            for (out, rgb) in out.as_chunks_mut::<4>().0.iter_mut().zip(row_of(planes[0], y).as_chunks::<3>().0.iter().skip(from)) {
                out.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            return;
        }
        if let Color::Palette(colors) = &self.image.color {
            self.read_palette(colors, row_of(planes[0], y), from, out);
            return;
        }
        let plain = self.image.alpha.is_none() && !self.image.planar && self.levels.is_none() && self.image.no_data.is_none();
        match (&self.image.color, self.image.bits, self.image.samples) {
            (Color::Rgb, 8, 3) if plain => {
                return paint(out, row_of(planes[0], y).as_chunks::<3>().0.iter().skip(from).map(|s| &s[..]), |s| [s[0], s[1], s[2]]);
            }
            (Color::Gray { inverted }, 1, 1) => {
                let (row, flip) = (row_of(planes[0], y), if *inverted { 0xff } else { 0 });
                for (i, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let byte = row.get((from + i) / 8).copied().unwrap_or(0) ^ flip;
                    let gray = if byte >> (7 - (from + i) % 8) & 1 == 1 { 255 } else { 0 };
                    out.copy_from_slice(&[gray, gray, gray, 255]);
                }
                return;
            }
            _ => {}
        }
        let channels = self.taken.len();
        self.samples.resize(out.len() / 4 * channels, 0);
        for (channel, &sample) in self.taken.iter().enumerate() {
            let (block, first, step) = if self.image.planar {
                (planes[sample.min(planes.len() - 1)], from, 1)
            } else {
                (planes[0], from * self.image.samples + sample, self.image.samples)
            };
            let places = self.samples.chunks_exact_mut(channels).enumerate();
            let places = places.map(|(i, samples)| (first + i * step, &mut samples[channel]));
            unpack(self.image, self.big_endian, self.levels, row_of(block, y), places);
        }
        self.convert(out);
        self.hide_no_data(planes[0], y, from, out);
    }

    fn read_palette(&self, colors: &[[u8; 3]], row: &[u8], from: usize, out: &mut [u8]) {
        let (bits, samples) = (self.image.bits, self.image.block_samples());
        for (i, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = (from + i) * samples;
            let index = match bits {
                8 => row.get(at).copied().unwrap_or(0) as usize,
                16 => number(row.get(at * 2..at * 2 + 2).unwrap_or(&[]), self.big_endian) as usize,
                _ => read_bits(row, at * bits, bits) as usize,
            };
            let [r, g, b] = colors.get(index).copied().unwrap_or([0; 3]);
            out.copy_from_slice(&[r, g, b, 255]);
        }
    }

    fn convert(&self, out: &mut [u8]) {
        let channels = self.taken.len();
        let pixels = || self.samples.chunks_exact(channels);
        match &self.image.color {
            Color::Gray { inverted: false } => paint(out, pixels(), |s| [s[0]; 3]),
            Color::Gray { inverted: true } => paint(out, pixels(), |s| [255 - s[0]; 3]),
            Color::Rgb | Color::Palette(_) => paint(out, pixels(), |s| [s[0], s[1], s[2]]),
            Color::Cmyk if self.image.color_samples() >= 4 => paint(out, pixels(), |s| from_cmyk(s[0], s[1], s[2], s[3])),
            Color::Cmyk => paint(out, pixels(), |s| from_cmyk(s[0], s[1], s[2], 0)),
            Color::YCbCr(how) => paint(out, pixels(), |s| from_ycbcr(how, s)),
            Color::Lab { signed: true } => paint(out, pixels(), |s| from_lab(s[0], s[1] as i8, s[2] as i8)),
            Color::Lab { signed: false } => {
                paint(out, pixels(), |s| from_lab(s[0], (s[1] ^ 0x80) as i8, (s[2] ^ 0x80) as i8));
            }
        }
        let Some((_, kind)) = self.image.alpha else { return };
        for (out, samples) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.samples.chunks_exact(channels)) {
            let alpha = samples[channels - 1];
            out[3] = alpha;
            if kind == Alpha::Associated && alpha > 0 {
                for color in &mut out[..3] {
                    *color = (*color as u32 * 255 / alpha as u32).min(255) as u8;
                }
            }
        }
    }

    /// Maps leave out the places they have no data for.
    fn hide_no_data(&self, block: &Block, y: usize, from: usize, out: &mut [u8]) {
        let no_data = self.image.no_data;
        let may_have = self.image.format == Format::Float || no_data.is_some();
        if !may_have || !matches!(self.image.bits, 8 | 16 | 24 | 32 | 64) {
            return;
        }
        for (i, out) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let value = value(self.image, self.big_endian, row_of(block, y), (from + i) * self.image.block_samples());
            if value.is_nan() || no_data.is_some_and(|no_data| is_same(value, no_data)) {
                out[3] = 0;
            }
        }
    }
}

/// Write one opaque pixel for every group of samples.
fn paint<'a>(out: &mut [u8], pixels: impl Iterator<Item = &'a [u8]>, color: impl Fn(&[u8]) -> [u8; 3]) {
    for (out, samples) in out.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
        let [r, g, b] = color(samples);
        out.copy_from_slice(&[r, g, b, 255]);
    }
}

/// The file writes the number as text, often with fewer digits than it has.
pub fn is_same(value: f64, no_data: f64) -> bool {
    value == no_data || value as f32 == no_data as f32
}

fn row_of(block: &Block, y: usize) -> &[u8] {
    block.data.get(y * block.row_bytes..(y + 1) * block.row_bytes).unwrap_or(&[])
}

/// Write samples of a row as 8 bits. `places` are their numbers in the row and where each goes.
fn unpack<'a>(
    image: &Image,
    big_endian: bool,
    levels: Option<Levels>,
    row: &[u8],
    places: impl Iterator<Item = (usize, &'a mut u8)>,
) {
    if let Some(Levels { low, high }) = levels {
        let scale = 255.0 / (high - low);
        return places.for_each(|(i, out)| *out = ((value(image, big_endian, row, i) - low) * scale + 0.5) as u8);
    }
    match image.bits {
        8 => places.for_each(|(i, out)| *out = row.get(i).copied().unwrap_or(0)),
        16 | 24 | 32 | 64 => {
            let size = image.bits / 8;
            let highest = if big_endian { 0 } else { size - 1 };
            places.for_each(|(i, out)| *out = row.get(i * size + highest).copied().unwrap_or(0));
        }
        bits @ 1..=15 => {
            let most = (1u32 << bits) - 1;
            places.for_each(|(i, out)| *out = (read_bits(row, i * bits, bits) * 255 / most) as u8);
        }
        // Sizes hardly anybody uses: the first 8 bits are enough.
        bits => places.for_each(|(i, out)| *out = read_bits(row, i * bits, 8) as u8),
    }
}

fn from_cmyk(cyan: u8, magenta: u8, yellow: u8, black: u8) -> [u8; 3] {
    [cyan, magenta, yellow].map(|ink| ((255 - ink as u32) * (255 - black as u32) / 255) as u8)
}

fn from_ycbcr(how: &YCbCr, s: &[u8]) -> [u8; 3] {
    let [red, green, blue] = how.coefficients;
    let [black, white, zero_b, most_b, zero_r, most_r] = how.range;
    let y = (s[0] as f32 - black) * 255.0 / (white - black);
    let cb = (s[1] as f32 - zero_b) * 127.0 / (most_b - zero_b);
    let cr = (s[2] as f32 - zero_r) * 127.0 / (most_r - zero_r);
    let r = y + cr * (2.0 - 2.0 * red);
    let b = y + cb * (2.0 - 2.0 * blue);
    let g = (y - red * r - blue * b) / green;
    [r, g, b].map(|value| (value + 0.5) as u8)
}

/// CIE L*a*b* of print (D50) to sRGB.
fn from_lab(l: u8, a: i8, b: i8) -> [u8; 3] {
    let y = (l as f32 / 2.55 + 16.0) / 116.0;
    let linear = |t: f32| if t > 6.0 / 29.0 { t * t * t } else { (t - 4.0 / 29.0) * 0.128_418_55 };
    let (x, y, z) = (0.9642 * linear(y + a as f32 / 500.0), linear(y), 0.8249 * linear(y - b as f32 / 200.0));
    let rgb = [
        3.134_136 * x - 1.617_386 * y - 0.490_662 * z,
        -0.978_795 * x + 1.916_254 * y + 0.033_443 * z,
        0.071_955 * x - 0.228_977 * y + 1.405_386 * z,
    ];
    rgb.map(|c| {
        let c = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0 + 0.5) as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_floats() {
        assert_eq!(small_float(0x3c00, 5, 10), 1.0);
        assert_eq!(small_float(0xc000, 5, 10), -2.0);
        assert_eq!(small_float(0x0001, 5, 10), 2f64.powi(-24));
        assert!(small_float(0x7c00, 5, 10).is_nan());
        assert_eq!(small_float(0x3f0000, 7, 16), 1.0);
    }

    #[test]
    fn lab_white_black_and_gray() {
        assert_eq!(from_lab(255, 0, 0), [255, 255, 255]);
        assert_eq!(from_lab(0, 0, 0), [0, 0, 0]);
        let [r, g, b] = from_lab(137, 0, 0); // L 53.6 is the middle of sRGB
        assert!([r, g, b].iter().all(|&c| (c as i32 - 128).abs() <= 2), "{r} {g} {b}");
        let [r, g, b] = from_lab(136, 80, 67); // close to pure red
        assert!(r > 240 && g < 40 && b < 40, "{r} {g} {b}");
    }

    #[test]
    fn ycbcr_of_the_usual_kind() {
        let usual = YCbCr { coefficients: [0.299, 0.587, 0.114], range: [0.0, 255.0, 128.0, 255.0, 128.0, 255.0] };
        assert_eq!(from_ycbcr(&usual, &[255, 128, 128]), [255, 255, 255]);
        let [r, g, b] = from_ycbcr(&usual, &[76, 85, 255]);
        assert!(r >= 253 && g <= 2 && b <= 2, "{r} {g} {b}");
    }
}
