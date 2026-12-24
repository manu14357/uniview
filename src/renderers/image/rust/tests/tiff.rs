//! Whole files, written by the test, drawn and compared pixel by pixel.

use std::cell::Cell;
use std::rc::Rc;

use uniview_tiff::{Area, Document, Picture, Source};

const SHORT: u16 = 3;
const LONG: u16 = 4;
const FLOAT: u16 = 11;
const LONG8: u16 = 16;

/// Writes TIFF files. Each page is its tags and its blocks.
#[derive(Clone)]
struct File {
    big_endian: bool,
    big: bool,
    pages: Vec<Page>,
}

#[derive(Clone, Default)]
struct Page {
    tags: Vec<(u16, u16, Vec<f64>)>,
    texts: Vec<(u16, &'static str)>,
    blocks: Vec<Vec<u8>>,
    tiled: bool,
}

impl Page {
    /// A page in strips, with the tags every page has.
    fn new(width: usize, height: usize, samples: usize, bits: usize, photometric: usize) -> Page {
        Page::default()
            .tag(256, LONG, &[width as f64])
            .tag(257, LONG, &[height as f64])
            .tag(258, SHORT, &vec![bits as f64; samples])
            .tag(262, SHORT, &[photometric as f64])
            .tag(277, SHORT, &[samples as f64])
    }

    fn tag(mut self, tag: u16, kind: u16, values: &[f64]) -> Page {
        self.tags.retain(|(other, ..)| *other != tag);
        self.tags.push((tag, kind, values.to_vec()));
        self
    }

    fn text(mut self, tag: u16, text: &'static str) -> Page {
        self.texts.push((tag, text));
        self
    }

    fn block(mut self, data: &[u8]) -> Page {
        self.blocks.push(data.to_vec());
        self
    }

    /// Cut 8-bit rows into tiles, filling up what is beyond the edge.
    fn tiles(mut self, data: &[u8], width: usize, samples: usize, side: usize) -> Page {
        let rows: Vec<&[u8]> = data.chunks(width * samples).collect();
        for top in (0..rows.len()).step_by(side) {
            for left in (0..width).step_by(side) {
                let pixel = |x: usize, y: usize, s: usize| rows.get(y).filter(|_| x < width).map_or(99, |row| row[x * samples + s]);
                let cells = (0..side).flat_map(|y| (0..side).flat_map(move |x| (0..samples).map(move |s| (x, y, s))));
                self.blocks.push(cells.map(|(x, y, s)| pixel(left + x, top + y, s)).collect());
            }
        }
        self.tiled = true;
        self.tag(322, SHORT, &[side as f64]).tag(323, SHORT, &[side as f64])
    }
}

fn file(page: Page) -> File {
    File { big_endian: false, big: false, pages: vec![page] }
}

impl File {
    fn number(&self, out: &mut Vec<u8>, value: u64, size: usize) {
        let bytes = value.to_le_bytes();
        let bytes = &bytes[..size];
        if self.big_endian {
            out.extend(bytes.iter().rev());
        } else {
            out.extend(bytes);
        }
    }

    fn finish(&self) -> Vec<u8> {
        let offset_size = if self.big { 8 } else { 4 };
        let mut out = if self.big_endian { b"MM".to_vec() } else { b"II".to_vec() };
        self.number(&mut out, if self.big { 43 } else { 42 }, 2);
        if self.big {
            self.number(&mut out, 8, 2);
            self.number(&mut out, 0, 2);
        }
        let mut next_at = out.len();
        self.number(&mut out, 0, offset_size);
        for page in &self.pages {
            let mut entries: Vec<(u16, u16, usize, Vec<u8>)> = Vec::new();
            for (tag, kind, values) in &page.tags {
                let mut bytes = Vec::new();
                for &value in values {
                    match *kind {
                        FLOAT => self.number(&mut bytes, (value as f32).to_bits() as u64, 4),
                        SHORT => self.number(&mut bytes, value as u64, 2),
                        LONG8 => self.number(&mut bytes, value as u64, 8),
                        _ => self.number(&mut bytes, value as u64, 4),
                    }
                }
                entries.push((*tag, *kind, values.len(), bytes));
            }
            entries.extend(page.texts.iter().map(|(tag, text)| (*tag, 2, text.len() + 1, [text.as_bytes(), b"\0"].concat())));
            let (mut offsets, mut sizes) = (Vec::new(), Vec::new());
            for block in &page.blocks {
                self.number(&mut offsets, out.len() as u64, 4);
                self.number(&mut sizes, block.len() as u64, 4);
                out.extend(block);
            }
            let has = |entries: &[(u16, u16, usize, Vec<u8>)], tag| entries.iter().any(|entry| entry.0 == tag);
            let (offset_tag, size_tag) = if page.tiled { (324, 325) } else { (273, 279) };
            if !has(&entries, offset_tag) {
                entries.push((offset_tag, LONG, page.blocks.len(), offsets));
            }
            if !has(&entries, size_tag) {
                entries.push((size_tag, LONG, page.blocks.len(), sizes));
            }
            entries.sort_by_key(|entry| entry.0);
            let mut directory = Vec::new();
            self.number(&mut directory, entries.len() as u64, if self.big { 8 } else { 2 });
            for (tag, kind, count, mut bytes) in entries {
                self.number(&mut directory, tag as u64, 2);
                self.number(&mut directory, kind as u64, 2);
                self.number(&mut directory, count as u64, offset_size);
                if bytes.len() > offset_size {
                    self.number(&mut directory, out.len() as u64, offset_size);
                    out.append(&mut bytes);
                } else {
                    bytes.resize(offset_size, 0);
                    directory.append(&mut bytes);
                }
            }
            let mut at = Vec::new();
            self.number(&mut at, out.len() as u64, offset_size);
            out[next_at..next_at + offset_size].copy_from_slice(&at);
            out.append(&mut directory);
            next_at = out.len();
            self.number(&mut out, 0, offset_size);
        }
        out
    }

    /// Open the file and draw a page whole.
    fn draw(&self, page: usize, shrink: usize) -> Picture {
        let mut document = Document::open(self.finish()).unwrap();
        let (width, height) = document.pages[page].size();
        document.draw(page, Area { x: 0, y: 0, width, height }, shrink).unwrap()
    }

    /// The first channel of every pixel of the first page.
    fn grays(&self) -> Vec<u8> {
        self.draw(0, 1).rgba.chunks(4).map(|pixel| pixel[0]).collect()
    }

    fn pixels(&self) -> Vec<[u8; 4]> {
        self.draw(0, 1).rgba.chunks(4).map(|pixel| pixel.try_into().unwrap()).collect()
    }
}

/// Both byte orders, with short and with long offsets.
fn all_kinds(page: &Page, data: impl Fn(bool) -> Vec<u8>) -> Vec<File> {
    let kinds = [(false, false), (true, false), (false, true), (true, true)];
    kinds.map(|(big_endian, big)| File { big_endian, big, pages: vec![page.clone().block(&data(big_endian))] }).to_vec()
}

#[test]
fn byte_orders_and_big_files() {
    for file in all_kinds(&Page::new(3, 1, 1, 16, 1), |big_endian| {
        [0u16, 0x8000, 0xffff].iter().flat_map(|v| if big_endian { v.to_be_bytes() } else { v.to_le_bytes() }).collect()
    }) {
        assert_eq!(file.grays(), [0, 0x80, 0xff]);
    }
}

#[test]
fn gray_of_few_bits() {
    for bits in 1..=15usize {
        // Every value once, or 16 of them, packed without gaps.
        let count = (1usize << bits).min(16);
        let value = |i: usize| (i * ((1 << bits) - 1) / (count - 1)) as u32;
        let mut packed = vec![0u8; (count * bits).div_ceil(8)];
        for i in 0..count {
            for bit in 0..bits {
                let at = i * bits + bit;
                packed[at / 8] |= ((value(i) >> (bits - 1 - bit) & 1) as u8) << (7 - at % 8);
            }
        }
        let expected: Vec<u8> = (0..count).map(|i| (value(i) * 255 / ((1 << bits) - 1)) as u8).collect();
        let page = |photometric| Page::new(count, 1, 1, bits, photometric).block(&packed);
        assert_eq!(file(page(1)).grays(), expected, "{bits} bits");
        let inverted: Vec<u8> = expected.iter().map(|v| 255 - v).collect();
        assert_eq!(file(page(0)).grays(), inverted, "{bits} bits, 0 is white");
    }
}

#[test]
fn colours() {
    let one = |samples, photometric, data: &[u8]| file(Page::new(1, 1, samples, 8, photometric).block(data)).pixels()[0];
    assert_eq!(one(3, 2, &[10, 20, 30]), [10, 20, 30, 255]);
    assert_eq!(one(4, 5, &[255, 0, 0, 0]), [0, 255, 255, 255]);
    assert_eq!(one(4, 5, &[0, 0, 0, 255]), [0, 0, 0, 255]);
    assert_eq!(one(3, 5, &[0, 0, 255]), [255, 255, 0, 255]);
    assert_eq!(one(3, 8, &[255, 0, 0]), [255, 255, 255, 255]);
    assert_eq!(one(3, 9, &[255, 128, 128]), [255, 255, 255, 255]);
    // A fourth sample nobody explains is not shown.
    assert_eq!(one(4, 2, &[10, 20, 30, 0]), [10, 20, 30, 255]);
    // What the tags promise and the samples do not keep is shown as gray.
    assert_eq!(one(1, 2, &[10]), [10, 10, 10, 255]);
}

#[test]
fn opacity() {
    let page = |kind: f64, data: &[u8]| file(Page::new(1, 1, 4, 8, 2).tag(338, SHORT, &[kind]).block(data)).pixels()[0];
    assert_eq!(page(2.0, &[10, 20, 30, 128]), [10, 20, 30, 128]);
    assert_eq!(page(1.0, &[64, 128, 0, 128]), [127, 255, 0, 128]);
    assert_eq!(page(1.0, &[0, 0, 0, 0]), [0, 0, 0, 0]);
    assert_eq!(page(0.0, &[10, 20, 30, 0]), [10, 20, 30, 255]);
}

#[test]
fn palettes_of_16_and_of_8_bits() {
    let colors = |scale: f64| [0.0, 1.0, 2.0, 3.0, 10.0, 11.0, 12.0, 13.0, 20.0, 21.0, 22.0, 23.0].map(|v| v * scale);
    for scale in [256.0, 1.0] {
        let page = Page::new(4, 1, 1, 2, 3).tag(320, SHORT, &colors(scale)).block(&[0b00011011]);
        assert_eq!(file(page).pixels(), [[0, 10, 20, 255], [1, 11, 21, 255], [2, 12, 22, 255], [3, 13, 23, 255]]);
    }
}

/// 5 × 5 pixels with three samples.
fn small_photo() -> Vec<u8> {
    (0..75).map(|i| i * 3).collect()
}

#[test]
fn strips_tiles_and_planes_give_the_same() {
    let photo = small_photo();
    let expected = file(Page::new(5, 5, 3, 8, 2).block(&photo)).draw(0, 1).rgba;
    let strips = photo.chunks(30).fold(Page::new(5, 5, 3, 8, 2).tag(278, LONG, &[2.0]), |page, strip| page.block(strip));
    let tiles = Page::new(5, 5, 3, 8, 2).tiles(&photo, 5, 3, 4);
    let mut planes = Page::new(5, 5, 3, 8, 2).tag(284, SHORT, &[2.0]).tag(278, LONG, &[3.0]);
    for sample in 0..3 {
        let plane: Vec<u8> = photo.iter().skip(sample).step_by(3).copied().collect();
        planes = planes.block(&plane[..15]).block(&plane[15..]);
    }
    // The first programs put the places of tiles into the tags for strips.
    let mut old_tiles = tiles.clone();
    old_tiles.tiled = false;
    for (name, page) in [("strips", strips), ("tiles", tiles), ("planes", planes), ("old tiles", old_tiles)] {
        assert_eq!(file(page).draw(0, 1).rgba, expected, "{name}");
    }
}

#[test]
fn what_old_programs_forget() {
    let photo = small_photo();
    let expected = file(Page::new(5, 5, 3, 8, 2).block(&photo)).draw(0, 1).rgba;
    let forgotten_sizes = Page::new(5, 5, 3, 8, 2).tag(279, LONG, &[0.0]).block(&photo);
    assert_eq!(file(forgotten_sizes).draw(0, 1).rgba, expected);
    let mut no_samples = Page::new(5, 5, 3, 8, 2).block(&photo);
    no_samples.tags.retain(|(tag, ..)| !matches!(tag, 277 | 262));
    assert_eq!(file(no_samples).draw(0, 1).rgba, expected);
    let too_many_rows = Page::new(5, 5, 3, 8, 2).tag(278, LONG, &[4294967295.0]).block(&photo);
    assert_eq!(file(too_many_rows).draw(0, 1).rgba, expected);
}

#[test]
fn differences_between_neighbours() {
    let page = |bits: usize, data: &[u8]| file(Page::new(3, 1, 1, bits, 1).tag(317, SHORT, &[2.0]).block(data)).grays();
    assert_eq!(page(8, &[10, 5, 250]), [10, 15, 9]);
    assert_eq!(page(16, &[0, 0x10, 0, 0x10, 0, 0xf0]), [0x10, 0x20, 0x10]);
    assert_eq!(page(4, &[0x12, 0xe0]), [17, 51, 17]);
    // Two pixels of 32 bits with a point, 0 and 1: the bytes by their weight, then their differences.
    let data = [0x00, 0x3f, 0xc1, 0x80, 0x80, 0x00, 0x00, 0x00];
    let float = Page::new(2, 1, 1, 32, 1).tag(339, SHORT, &[3.0]).tag(317, SHORT, &[3.0]).block(&data);
    assert_eq!(file(float).grays(), [0, 255]);
}

#[test]
fn numbers_with_a_point_and_signs_are_spread_over_the_grays() {
    let floats = |values: &[f32]| -> Vec<u8> { values.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let page = Page::new(3, 1, 1, 32, 1).tag(339, SHORT, &[3.0]);
    assert_eq!(file(page.clone().block(&floats(&[0.0, 0.5, 0.25]))).grays(), [0, 128, 64]);
    assert_eq!(file(page.clone().block(&floats(&[-100.0, 0.0, 100.0]))).grays(), [0, 127, 255]);
    assert_eq!(file(page.clone().block(&floats(&[7.0, 7.0, 7.0]))).grays(), [128, 128, 128]);
    // Places without data are left out, and do not count for the spread.
    let hidden = page.clone().text(42113, "-9999").block(&floats(&[-9999.0, 10.0, 20.0]));
    assert_eq!(file(hidden).pixels(), [[0, 0, 0, 0], [0, 0, 0, 255], [255, 255, 255, 255]]);
    let hidden = page.block(&floats(&[f32::NAN, 10.0, 20.0]));
    assert_eq!(file(hidden).pixels()[0][3], 0);
    let signed = Page::new(3, 1, 1, 8, 1).tag(339, SHORT, &[2.0]).block(&[0x80, 0, 0x7f]);
    assert_eq!(file(signed).grays(), [0, 128, 255]);
}

#[test]
fn dim_pictures_of_12_bit_cameras_are_shown_bright() {
    let data: Vec<u8> = [0u16, 2000, 4095].iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(file(Page::new(3, 1, 1, 16, 1).block(&data)).grays(), [0, 125, 255]);
}

#[test]
fn shared_colour_differences() {
    // 3 × 3 pixels; every 2 × 2 of them share their colour: four Y, Cb, Cr.
    let data = [
        [10, 20, 40, 50, 128, 128],
        [30, 99, 60, 99, 128, 128],
        [70, 80, 99, 99, 128, 128],
        [90, 99, 99, 99, 128, 128],
    ];
    let page = Page::new(3, 3, 3, 8, 6).tag(530, SHORT, &[2.0, 2.0]).block(&data.concat());
    assert_eq!(file(page).grays(), [10, 20, 30, 40, 50, 60, 70, 80, 90]);
}

#[test]
fn packed_in_the_usual_ways() {
    let photo = small_photo();
    let expected = file(Page::new(5, 5, 3, 8, 2).block(&photo)).draw(0, 1).rgba;
    let copied: Vec<u8> = photo.chunks(75).flat_map(|chunk| [&[chunk.len() as u8 - 1], chunk].concat()).collect();
    // Deflate without compression: the header, one stored block, and no checksum.
    let stored = [&[0x78, 0x01, 0x01, 75, 0, !75, 0xff], &photo[..]].concat();
    let raw = [&[0x01, 75, 0, !75, 0xff], &photo[..]].concat();
    // Deflate that breaks off keeps what came before.
    let page = Page::new(5, 5, 3, 8, 2).tag(259, LONG, &[8.0]).block(&stored[..22]);
    let picture = file(page).draw(0, 1);
    assert!(picture.damaged);
    assert_eq!(picture.rgba[..20], expected[..20]);
    for (name, number, data) in [("PackBits", 32773.0, &copied), ("Deflate", 8.0, &stored), ("old Deflate", 32946.0, &raw)] {
        let page = Page::new(5, 5, 3, 8, 2).tag(259, LONG, &[number]).block(data);
        assert_eq!(file(page).draw(0, 1).rgba, expected, "{name}");
    }
}

#[test]
fn bits_in_the_other_order() {
    let page = Page::new(8, 1, 1, 1, 1).tag(266, SHORT, &[2.0]).block(&[0b0000_0011]);
    assert_eq!(file(page).grays(), [255, 255, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn pages_and_their_small_versions() {
    let gray = |side: usize, value: u8| Page::new(side, side, 1, 8, 1).block(&vec![value; side * side]);
    let small = |side, value| gray(side, value).tag(254, LONG, &[1.0]);
    let mask = gray(8, 7).tag(254, LONG, &[4.0]);
    let file = File { big_endian: true, big: false, pages: vec![gray(8, 10), small(4, 11), small(2, 12), mask, gray(6, 20)] };
    let document = Document::open(file.finish()).unwrap();
    assert_eq!(document.pages.len(), 2);
    assert_eq!(document.pages[1].size(), (6, 6));
    let drawn = |page, shrink| {
        let picture = file.draw(page, shrink);
        (picture.width, picture.rgba[0])
    };
    assert_eq!(drawn(0, 1), (8, 10));
    assert_eq!(drawn(0, 2), (4, 11));
    assert_eq!(drawn(0, 4), (2, 12));
    assert_eq!(drawn(1, 2), (3, 20));
    // Nothing but small versions: they are the pages.
    let only = File { big_endian: false, big: false, pages: vec![small(4, 11), small(2, 12)] };
    assert_eq!(Document::open(only.finish()).unwrap().pages.len(), 2);
}

#[test]
fn pieces_fit_together_whichever_way_the_page_is_turned() {
    let (width, height) = (37, 23);
    for bits in [1usize, 8] {
        let row = (width * bits).div_ceil(8);
        let data: Vec<u8> = (0..row * height).map(|i| (i * 89 + i / 7 * 31) as u8).collect();
        for orientation in 1..=8 {
            let page = Page::new(width, height, 1, bits, 1).tag(274, SHORT, &[orientation as f64]).tag(278, LONG, &[5.0]);
            let page = data.chunks(row * 5).fold(page, |page, strip| page.block(strip));
            let mut document = Document::open(file(page).finish()).unwrap();
            let (width, height) = document.pages[0].size();
            let full = document.draw(0, Area { x: 0, y: 0, width, height }, 1).unwrap();
            for shrink in [1, 2, 4, 8] {
                let whole = document.draw(0, Area { x: 0, y: 0, width, height }, shrink).unwrap();
                assert_eq!((whole.width, whole.height), (width.div_ceil(shrink), height.div_ceil(shrink)));
                // Every pixel is the average of its square in the full picture.
                for y in 0..whole.height {
                    for x in 0..whole.width {
                        let cells = (y * shrink..((y + 1) * shrink).min(height))
                            .flat_map(|fy| (x * shrink..((x + 1) * shrink).min(width)).map(move |fx| (fx, fy)));
                        let values: Vec<f64> = cells.map(|(fx, fy)| full.rgba[(fy * width + fx) * 4] as f64).collect();
                        let average = values.iter().sum::<f64>() / values.len() as f64;
                        let drawn = whole.rgba[(y * whole.width + x) * 4] as f64;
                        assert!((drawn - average).abs() <= 1.0, "{bits} bits, turned {orientation}, by {shrink}: {drawn} {average}");
                    }
                }
                let (left, top) = (shrink, 2 * shrink);
                let piece = document.draw(0, Area { x: left, y: top, width: 999, height: 999 }, shrink).unwrap();
                for (y, row) in piece.rgba.chunks(piece.width * 4).enumerate() {
                    let from = ((y + top / shrink) * whole.width + left / shrink) * 4;
                    assert_eq!(row, &whole.rgba[from..from + row.len()], "{bits} bits, turned {orientation}, by {shrink}");
                }
            }
        }
    }
}

#[test]
fn pixels_that_are_not_square() {
    let shape = |page: Page| Document::open(file(page.block(&[0])).finish()).unwrap().pages[0].aspect();
    let fax = Page::new(1, 1, 1, 8, 1).tag(282, FLOAT, &[204.0]).tag(283, FLOAT, &[98.0]);
    assert!((shape(fax.clone()) - 98.0 / 204.0).abs() < 1e-6);
    assert!((shape(fax.tag(274, SHORT, &[6.0])) - 204.0 / 98.0).abs() < 1e-6);
    assert_eq!(shape(Page::new(1, 1, 1, 8, 1).tag(282, FLOAT, &[1e9]).tag(283, FLOAT, &[1.0])), 1.0);
    assert_eq!(shape(Page::new(1, 1, 1, 8, 1).tag(282, FLOAT, &[0.0]).tag(283, FLOAT, &[0.0])), 1.0);
}

#[test]
fn describes_the_file() {
    let page = Page::new(2, 1, 1, 8, 1).text(270, "A \"plan\"\n").text(315, "Ann").block(&[0, 0]);
    let described = Document::open(file(page.tag(282, FLOAT, &[300.0]).tag(283, FLOAT, &[300.0])).finish()).unwrap().describe();
    assert_eq!(
        described,
        r#"{"title":"A \"plan\"","author":"Ann","pages":[{"width":2,"height":1,"aspect":1,"resolution":300}]}"#
    );
}

#[test]
fn a_damaged_part_is_left_out_and_reported() {
    let page = Page::new(2, 4, 1, 8, 1).tag(278, LONG, &[2.0]).block(&[1, 2, 3, 4]).block(&[5, 6]);
    let picture = file(page).draw(0, 1);
    assert!(picture.damaged);
    let opacity: Vec<u8> = picture.rgba.chunks(4).map(|pixel| pixel[3]).collect();
    assert_eq!(opacity, [255, 255, 255, 255, 255, 255, 0, 0]);
    assert!(!file(Page::new(1, 1, 1, 8, 1).block(&[1])).draw(0, 1).damaged);
}

#[test]
fn refusals_say_why() {
    let open = |data: &[u8]| Document::open(data.to_vec()).err().unwrap();
    assert!(open(b"").starts_with("[empty]"));
    assert!(open(b"GIF89a").starts_with("[damaged]"));
    assert!(open(b"II*\0\xff\xff\0\0").starts_with("[damaged]"));
    assert!(open(b"EP*\0").starts_with("[unsupported]"));
    let draw = |page: Page| {
        let mut document = Document::open(file(page).finish()).unwrap();
        document.draw(0, Area { x: 0, y: 0, width: 1, height: 1 }, 1).err().unwrap()
    };
    let packed = draw(Page::new(1, 1, 1, 8, 1).tag(259, LONG, &[50000.0]).block(&[0]));
    assert!(packed.starts_with("[unsupported]") && packed.contains("Zstandard"));
    assert!(draw(Page::new(1, 1, 1, 8, 1).tag(258, SHORT, &[5.0, 6.0]).block(&[0])).starts_with("[unsupported]"));
    let huge = Page::new(1_000_000, 1_000_000, 1, 8, 1).block(&[0]);
    let mut document = Document::open(file(huge).finish()).unwrap();
    assert!(document.draw(0, Area { x: 0, y: 0, width: 1_000_000, height: 1_000_000 }, 1).is_err());
    assert!(document.draw(9, Area { x: 0, y: 0, width: 1, height: 1 }, 1).is_err());
}

#[test]
fn directories_that_point_to_each_other_end() {
    let mut data = file(Page::new(1, 1, 1, 8, 1).block(&[1])).finish();
    let end = data.len() - 4;
    let first: [u8; 4] = data[4..8].try_into().unwrap();
    data[end..].copy_from_slice(&first);
    assert_eq!(Document::open(data).unwrap().pages.len(), 1);
}

/// A file that is not in memory.
fn on_demand(data: Vec<u8>) -> Source {
    Source::on_demand(data.len() as u64, Box::new(move |at, size| data[at as usize..][..size].to_vec()))
}

#[test]
fn of_a_file_larger_than_the_memory_only_what_is_shown_is_read() {
    // Two pages of three strips each, all of them behind the first 5 GB.
    const FAR: u64 = 5 << 30;
    const STRIP: u64 = 1 << 20;
    let page = |first: u64| {
        let offsets: Vec<f64> = (0..3).map(|i| (first + i * STRIP) as f64).collect();
        Page::new(1024, 3072, 1, 8, 1).tag(278, LONG, &[1024.0]).tag(273, LONG8, &offsets).tag(279, LONG8, &[STRIP as f64; 3])
    };
    let head = File { big_endian: false, big: true, pages: vec![page(FAR), page(FAR + 3 * STRIP)] }.finish();
    let loaded = Rc::new(Cell::new(0));
    let count = loaded.clone();
    let read = move |at: u64, size: usize| {
        count.set(count.get() + size);
        let byte = |at: u64| head.get(at as usize).copied().unwrap_or((at.saturating_sub(FAR) / STRIP * 10) as u8);
        (at..at + size as u64).map(byte).collect()
    };
    let mut document = Document::open(Source::on_demand(FAR + 6 * STRIP, Box::new(read))).unwrap();
    assert_eq!(document.pages.len(), 2);
    let before = loaded.get();
    let picture = document.draw(1, Area { x: 0, y: 1500, width: 1024, height: 1000 }, 4).unwrap();
    assert!(!picture.damaged);
    assert_eq!((picture.rgba[0], picture.rgba[picture.rgba.len() - 4]), (40, 50));
    assert_eq!((loaded.get() - before) as u64, 2 * STRIP);
}

#[test]
fn random_damage_never_stops_the_engine() {
    let photo = small_photo();
    let bits: Vec<u8> = (0..200u8).map(|i| i.wrapping_mul(73)).collect();
    let mut seeds = vec![
        File { big_endian: true, big: true, pages: vec![Page::new(5, 5, 3, 8, 2).tiles(&photo, 5, 3, 4), Page::new(5, 5, 3, 8, 2).block(&photo)] },
        file(Page::new(3, 3, 3, 8, 6).tag(530, SHORT, &[2.0, 2.0]).block(&photo)),
        file(Page::new(5, 5, 3, 8, 2).tag(284, SHORT, &[2.0]).block(&photo).block(&photo).block(&photo)),
        file(Page::new(4, 1, 1, 2, 3).tag(320, SHORT, &[0.0; 12]).block(&[0x1b])),
    ];
    for packing in [2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 32771.0, 32773.0, 32809.0] {
        let width = if packing == 32809.0 { (20, 4) } else { (40, 1) };
        seeds.push(file(Page::new(width.0, 12, 1, width.1, 0).tag(259, LONG, &[packing]).tag(292, LONG, &[1.0]).block(&bits)));
    }
    let mut state = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for seed in seeds {
        let good = seed.finish();
        for round in 0..1500 {
            let mut data = good.clone();
            for _ in 0..1 + random(5) {
                let at = random(data.len());
                data[at] = [0, 1, 0x7f, 0xff, random(256) as u8][random(5)];
            }
            if round % 4 == 0 {
                data.truncate(random(data.len()));
            }
            let mut on_demand = Document::open(on_demand(data.clone())).ok();
            let Ok(mut document) = Document::open(data) else {
                assert!(on_demand.is_none());
                continue;
            };
            for page in 0..document.pages.len().min(3) {
                let (width, height) = document.pages[page].size();
                let shrink = 1 << random(5);
                let area = Area { x: 0, y: 0, width: width.min(3000), height: height.min(300) };
                let drawn = [&mut document, on_demand.as_mut().unwrap()].map(|d| d.draw(page, area, shrink).map(|p| (p.rgba, p.damaged)));
                assert!(drawn[0] == drawn[1]);
                let _ = document.draw(page, Area { x: random(50), y: random(50), width: 20, height: 20 }, 1);
            }
        }
    }
}
