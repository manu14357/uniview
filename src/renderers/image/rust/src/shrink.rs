//! Making a picture smaller: every pixel is the average of a square of them.

use std::ops::Range;

/// The colours of a row of squares, added up until all their rows are in.
pub struct Sums {
    /// Pixels on a side of a square.
    shrink: usize,
    /// Pixels the first square lacks.
    phase: usize,
    /// Red, green and blue by opacity, and the opacity; or the 1 bits and all bits.
    squares: Vec<[u32; 4]>,
    rows: u32,
}

impl Sums {
    pub fn new(width: usize, shrink: usize, phase: usize) -> Sums {
        Sums { shrink, phase, squares: vec![[0; 4]; width], rows: 0 }
    }

    /// Add a row of RGBA pixels.
    pub fn add_pixels(&mut self, line: &[u8]) {
        let mut pixels = line.as_chunks::<4>().0.iter();
        let mut room = self.shrink - self.phase;
        for sum in &mut self.squares {
            for pixel in pixels.by_ref().take(room) {
                let alpha = pixel[3] as u32;
                sum[0] += pixel[0] as u32 * alpha;
                sum[1] += pixel[1] as u32 * alpha;
                sum[2] += pixel[2] as u32 * alpha;
                sum[3] += alpha;
            }
            room = self.shrink;
        }
        self.rows += 1;
    }

    /// Write the averages of the rows added so far, and start again.
    pub fn finish_pixels(&mut self, out: &mut [u8]) {
        let count = (self.rows * self.shrink as u32).max(1);
        for (out, sum) in out.as_chunks_mut::<4>().0.iter_mut().zip(&mut self.squares) {
            let [r, g, b, alpha] = std::mem::take(sum);
            if alpha > 0 {
                let color = |sum: u32| ((sum + alpha / 2) / alpha) as u8;
                // A square that is cut off by the edge is no reason to fade it.
                let opacity = if alpha.is_multiple_of(255) { 255 } else { (alpha / count).clamp(1, 255) as u8 };
                out.copy_from_slice(&[color(r), color(g), color(b), opacity]);
            }
        }
        self.rows = 0;
    }

    /// Add the bits from `first` on, which are the pixels `part` of a row.
    pub fn add_bits(&mut self, bits: &[u8], first: usize, part: Range<usize>) {
        let mut x = part.start;
        while x < part.end {
            let square = (x + self.phase) / self.shrink;
            let end = ((square + 1) * self.shrink - self.phase).min(part.end);
            let (from, to) = (first + x - part.start, first + end - part.start);
            if let Some(sum) = self.squares.get_mut(square) {
                sum[0] += ones(bits, from, to);
                sum[1] += (to - from) as u32;
            }
            x = end;
        }
    }

    /// Write the averages of the bits added so far, and start again.
    pub fn finish_bits(&mut self, ones_are_black: bool, out: &mut [u8]) {
        for (out, sum) in out.as_chunks_mut::<4>().0.iter_mut().zip(&mut self.squares) {
            let [ones, all, ..] = std::mem::take(sum);
            if all > 0 {
                let light = if ones_are_black { all - ones } else { ones };
                let gray = (light * 255 / all) as u8;
                out.copy_from_slice(&[gray, gray, gray, 255]);
            }
        }
    }
}

/// How many of the bits `from..to` are 1.
fn ones(bits: &[u8], from: usize, to: usize) -> u32 {
    let byte = |i: usize| bits.get(i).copied().unwrap_or(0);
    let (first, last) = (from / 8, to / 8);
    let (head, tail) = (0xffu8 >> (from % 8), !(0xffu8 >> (to % 8)));
    if first == last {
        return (byte(first) & head & tail).count_ones();
    }
    let middle: u32 = bits.get(first + 1..last).unwrap_or(&[]).iter().map(|byte| byte.count_ones()).sum();
    (byte(first) & head).count_ones() + middle + (byte(last) & tail).count_ones()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_bits() {
        assert_eq!(ones(&[0xff, 0xff, 0xff], 3, 21), 18);
        assert_eq!(ones(&[0xff], 2, 5), 3);
        assert_eq!(ones(&[0xff], 0, 8), 8);
        assert_eq!(ones(&[0x0f, 0xf0], 4, 12), 8);
    }

    #[test]
    fn averages_squares_that_are_cut_off_at_either_end() {
        let gray = |values: &[u8]| values.iter().flat_map(|&v| [v, v, v, 255]).collect::<Vec<u8>>();
        let mut out = [0; 8];
        let mut sums = Sums::new(2, 2, 0);
        sums.add_pixels(&gray(&[10, 20, 40]));
        sums.add_pixels(&gray(&[30, 40, 60]));
        sums.finish_pixels(&mut out);
        assert_eq!(out, [25, 25, 25, 255, 50, 50, 50, 255]);
        let mut sums = Sums::new(2, 2, 1);
        sums.add_pixels(&gray(&[10, 20, 40]));
        sums.finish_pixels(&mut out);
        assert_eq!(out, [10, 10, 10, 255, 30, 30, 30, 255]);
    }

    #[test]
    fn transparent_pixels_give_no_colour() {
        let mut out = [0; 4];
        let mut sums = Sums::new(1, 2, 0);
        sums.add_pixels(&[200, 0, 0, 255, 0, 99, 0, 0]);
        sums.add_pixels(&[200, 0, 0, 254, 0, 99, 0, 0]);
        sums.finish_pixels(&mut out);
        assert_eq!(out, [200, 0, 0, 127]);
    }
}
