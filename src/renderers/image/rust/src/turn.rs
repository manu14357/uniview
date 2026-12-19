//! The eight ways an image can be turned and mirrored, numbered as in Exif.

/// A piece of a page, in pixels of its full size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// Whether the stored columns, and the stored rows, are shown backwards.
pub fn is_backwards(orientation: usize) -> (bool, bool) {
    (matches!(orientation, 2 | 3 | 7 | 8), matches!(orientation, 3 | 4 | 6 | 7))
}

/// Where an area of the page as shown, which is `width` × `height`, is in the image as stored.
pub fn stored_area(area: Area, orientation: usize, width: usize, height: usize) -> Area {
    let Area { x, y, width: w, height: h } = area;
    let (from_right, from_bottom) = (width - x - w, height - y - h);
    let (x, y, width, height) = match orientation {
        2 => (from_right, y, w, h),
        3 => (from_right, from_bottom, w, h),
        4 => (x, from_bottom, w, h),
        5 => (y, x, h, w),
        6 => (y, from_right, h, w),
        7 => (from_bottom, from_right, h, w),
        8 => (from_bottom, x, h, w),
        _ => (x, y, w, h),
    };
    Area { x, y, width, height }
}

/// Turn a picture of `width` × `height` RGBA pixels from how it is stored to how it is shown.
pub fn turned(width: usize, height: usize, mut rgba: Vec<u8>, orientation: usize) -> (usize, usize, Vec<u8>) {
    if matches!(orientation, 3 | 4) {
        reverse(&mut rgba);
    }
    if matches!(orientation, 2 | 4) {
        rgba.chunks_exact_mut(width * 4).for_each(reverse);
    }
    if orientation < 5 {
        return (width, height, rgba);
    }
    let (backwards_x, backwards_y) = is_backwards(orientation);
    let mut out = vec![0; rgba.len()];
    for (y, row) in out.chunks_exact_mut(height * 4).enumerate() {
        let from_x = if backwards_x { width - 1 - y } else { y };
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let from_y = if backwards_y { height - 1 - x } else { x };
            pixel.copy_from_slice(&rgba[(from_y * width + from_x) * 4..][..4]);
        }
    }
    (height, width, out)
}

/// The same pixels from the last to the first.
fn reverse(pixels: &mut [u8]) {
    let count = pixels.len() / 4;
    for i in 0..count / 2 {
        let (head, tail) = pixels.split_at_mut((count - 1 - i) * 4);
        head[i * 4..i * 4 + 4].swap_with_slice(&mut tail[..4]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows of three pixels, each with its number.
    fn picture() -> Vec<u8> {
        (1..=6).flat_map(|i| [i, 0, 0, 255]).collect()
    }

    #[test]
    fn turns_all_eight_ways() {
        // What is in the first stored row and column is said by the standard:
        // 6, for example, has the top of the page in its right column.
        let expected: [(usize, [u8; 6]); 8] = [
            (3, [1, 2, 3, 4, 5, 6]),
            (3, [3, 2, 1, 6, 5, 4]),
            (3, [6, 5, 4, 3, 2, 1]),
            (3, [4, 5, 6, 1, 2, 3]),
            (2, [1, 4, 2, 5, 3, 6]),
            (2, [4, 1, 5, 2, 6, 3]),
            (2, [6, 3, 5, 2, 4, 1]),
            (2, [3, 6, 2, 5, 1, 4]),
        ];
        for (i, (width, numbers)) in expected.into_iter().enumerate() {
            let (w, h, rgba) = turned(3, 2, picture(), i + 1);
            assert_eq!((w, h), (width, 6 / width));
            assert_eq!(rgba.chunks(4).map(|p| p[0]).collect::<Vec<_>>(), numbers, "orientation {}", i + 1);
        }
    }

    #[test]
    fn finds_the_stored_place_of_every_shown_pixel() {
        for orientation in 1..=8 {
            let (width, height, shown) = turned(3, 2, picture(), orientation);
            for y in 0..height {
                for x in 0..width {
                    let area = stored_area(Area { x, y, width: 1, height: 1 }, orientation, width, height);
                    assert_eq!(shown[(y * width + x) * 4] as usize, area.y * 3 + area.x + 1, "orientation {orientation}");
                }
            }
        }
    }
}
