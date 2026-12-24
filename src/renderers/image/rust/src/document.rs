//! A file with its pages, drawn in pieces and in smaller sizes.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::color::{is_same, needs_levels, value, Levels, RowReader};
use crate::file::{tag, Directory, Tiff};
use crate::image::{Block, Color, Format, Image, Role};
use crate::shrink::Sums;
use crate::source::Source;
use crate::turn::{is_backwards, stored_area, turned, Area};
use crate::DAMAGED;

/// More directories than any real document has pages.
const MAX_DIRECTORIES: usize = 20_000;
/// Unpacked strips and tiles kept for the next piece of the page, in bytes.
const KEPT: usize = 256 << 20;
/// Most pixels drawn at a time.
const MAX_PIXELS: usize = 1 << 26;
/// Most pixels a side may be made smaller by.
const MAX_SHRINK: usize = 128;
/// Blocks looked at to find the darkest and the lightest value.
const MEASURED_BLOCKS: usize = 2000;

pub struct Page {
    /// The image itself, then the small versions of it that the file brings along.
    versions: Vec<Image>,
    /// Found at the first drawing.
    levels: Option<Option<Levels>>,
}

/// Blocks that stay unpacked, by page, version and number.
#[derive(Default)]
struct Kept {
    blocks: HashMap<[usize; 3], (u64, Rc<Block>)>,
    size: usize,
    /// Counts the uses, to tell which block was not used for longest.
    clock: u64,
}

impl Kept {
    fn find(&mut self, key: [usize; 3]) -> Option<Rc<Block>> {
        self.clock += 1;
        let (used, block) = self.blocks.get_mut(&key)?;
        *used = self.clock;
        Some(block.clone())
    }

    fn add(&mut self, key: [usize; 3], block: Rc<Block>) {
        self.size += block.data.len();
        self.blocks.insert(key, (self.clock, block));
        if self.size <= KEPT {
            return;
        }
        // Half of them go at once, as looking for the oldest takes time.
        let mut ages: Vec<u64> = self.blocks.values().map(|(used, _)| *used).collect();
        let middle = ages.len() / 2;
        let limit = *ages.select_nth_unstable(middle).1;
        let clock = self.clock;
        self.blocks.retain(|_, (used, _)| *used >= limit || *used == clock);
        self.size = self.blocks.values().map(|(_, block)| block.data.len()).sum();
    }
}

pub struct Document {
    tiff: Tiff,
    pub pages: Vec<Page>,
    title: String,
    author: String,
    kept: Kept,
}

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    /// Some of it could not be read and is missing.
    pub damaged: bool,
}

impl Page {
    fn new(image: Image) -> Page {
        Page { versions: vec![image], levels: None }
    }

    /// Width and height as shown, after turning.
    pub fn size(&self) -> (usize, usize) {
        let Image { width, height, orientation, .. } = self.versions[0];
        if orientation >= 5 {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// Width of a pixel by its height, as shown.
    pub fn aspect(&self) -> f64 {
        let Image { aspect, orientation, .. } = self.versions[0];
        if orientation >= 5 {
            1.0 / aspect
        } else {
            aspect
        }
    }
}

impl Document {
    pub fn open(source: impl Into<Source>) -> Result<Document, String> {
        let (tiff, mut next) = Tiff::open(source.into())?;
        let (mut title, mut author) = (String::new(), String::new());
        let mut images: Vec<Image> = Vec::new();
        let mut seen = HashSet::new();
        // Each is read completely before the next one, so that a large file is gone through only once.
        while next != 0 && seen.len() < MAX_DIRECTORIES && seen.insert(next) {
            let Some((directory, after)) = tiff.directory(next) else { break };
            next = after;
            for (text, tag) in [(&mut title, tag::DESCRIPTION), (&mut author, tag::ARTIST)] {
                if text.is_empty() {
                    *text = directory.text(&tiff, tag);
                }
            }
            // Small versions may hang below their page instead of following it.
            let below: Vec<Directory> = (directory.numbers(&tiff, tag::SUB_DIRECTORIES, 32).into_iter())
                .filter_map(|at| tiff.directory(at).map(|(directory, _)| directory))
                .collect();
            let Some(image) = Image::read(&tiff, directory) else { continue };
            images.push(image);
            images.extend(below.into_iter().filter_map(|below| Image::read(&tiff, below)).filter(|i| i.role == Role::Smaller));
        }
        // A file of nothing but small versions shows them.
        let only_small = !images.iter().any(|image| image.role == Role::Page);
        let mut pages: Vec<Page> = Vec::new();
        for image in images {
            match pages.last_mut() {
                _ if image.role == Role::Page || only_small => pages.push(Page::new(image)),
                Some(page) if image.role == Role::Smaller && is_smaller(&page.versions[0], &image) => page.versions.push(image),
                _ => {}
            }
        }
        if pages.is_empty() {
            return Err(DAMAGED.into());
        }
        Ok(Document { tiff, pages, title, author, kept: Kept::default() })
    }

    /// The pages as JSON: size, shape of a pixel, pixels per inch.
    pub fn describe(&self) -> String {
        let pages = self.pages.iter().map(|page| {
            let ((width, height), aspect) = (page.size(), page.aspect());
            let resolution = page.versions[0].resolution.map_or(String::new(), |r| format!(",\"resolution\":{r}"));
            format!("{{\"width\":{width},\"height\":{height},\"aspect\":{aspect}{resolution}}}")
        });
        let pages = pages.collect::<Vec<_>>().join(",");
        format!("{{\"title\":{},\"author\":{},\"pages\":[{pages}]}}", quoted(&self.title), quoted(&self.author))
    }

    /// Draw a piece of a page, each pixel the average of `shrink` × `shrink`.
    /// Its corner should be a multiple of `shrink`, so that pieces fit together.
    pub fn draw(&mut self, page: usize, area: Area, shrink: usize) -> Result<Picture, String> {
        let shown = self.pages.get(page).ok_or("This page does not exist.")?;
        let image = &shown.versions[0];
        image.check(&self.tiff)?;
        let shrink = shrink.clamp(1, MAX_SHRINK);
        let (width, height) = shown.size();
        let (x, y) = (area.x.min(width), area.y.min(height));
        let area = Area { x, y, width: area.width.min(width - x), height: area.height.min(height - y) };
        if area.width == 0 || area.height == 0 {
            return Err("There is nothing to draw here.".into());
        }
        // A small version of the whole page saves most of the work.
        let stored = stored_area(area, image.orientation, width, height);
        let small = (1..shown.versions.len()).rev().find(|&i| {
            let small = &shown.versions[i];
            small.check(&self.tiff).is_ok() && small.width * shrink >= image.width
        });
        if let Some(i) = small.filter(|_| shrink > 1 && (area.width, area.height) == (width, height)) {
            let Image { width, height, .. } = shown.versions[i];
            let shrink = (shrink * width / image.width).max(1);
            let picture = self.draw_version(page, i, Area { x: 0, y: 0, width, height }, shrink);
            if picture.as_ref().is_ok_and(|picture| !picture.damaged) {
                return picture;
            }
        }
        self.draw_version(page, 0, stored, shrink)
    }

    /// Draw an area given as it is stored, and turn the result.
    fn draw_version(&mut self, page: usize, version: usize, area: Area, shrink: usize) -> Result<Picture, String> {
        let (out_width, out_height) = (area.width.div_ceil(shrink), area.height.div_ceil(shrink));
        let mut rgba = Vec::new();
        if out_width * out_height > MAX_PIXELS || rgba.try_reserve_exact(out_width * out_height * 4).is_err() {
            return Err("This picture is too large to be drawn at once.".into());
        }
        rgba.resize(out_width * out_height * 4, 0);

        let levels = self.levels(page);
        let orientation = self.pages[page].versions[0].orientation;
        let image = &self.pages[page].versions[version];
        let (block_width, block_height, image_width) = (image.block_width, image.block_height, image.width);
        let (across, sheet) = (image.across, image.across * image.down);
        let planes = if image.planar { image.samples } else { 1 };
        // Scanned drawings: the bits are counted without making pixels of them.
        let ones_are_black = match image.color {
            Color::Gray { inverted } if image.bits == 1 && image.samples == 1 && shrink > 1 => Some(inverted),
            _ => None,
        };
        // Where an axis is shown backwards, its first square is the one that is cut off.
        let (backwards_x, backwards_y) = is_backwards(orientation);
        let lacking = |size: usize, backwards: bool| if backwards { (shrink - size % shrink) % shrink } else { 0 };
        let (phase_x, phase_y) = (lacking(area.width, backwards_x), lacking(area.height, backwards_y));
        let mut sums = Sums::new(if shrink > 1 { out_width } else { 0 }, shrink, phase_x);
        let mut line = vec![0u8; if shrink > 1 { area.width * 4 } else { 0 }];

        let columns = area.x / block_width..(area.x + area.width - 1) / block_width + 1;
        let mut damaged = false;
        let mut row = 0;
        while row < area.height {
            let first = area.y + row;
            let block_row = first / block_height;
            let mut blocks = Vec::new();
            for column in columns.clone() {
                for plane in 0..planes {
                    blocks.push(self.block([page, version, plane * sheet + block_row * across + column]));
                }
            }
            damaged |= blocks.iter().any(|block| block.damaged);
            let mut reader = RowReader::new(&self.pages[page].versions[version], &self.tiff, levels);
            let parts: Vec<Vec<&Block>> = blocks.chunks(planes).map(|parts| parts.iter().map(Rc::as_ref).collect()).collect();

            let last = ((block_row + 1) * block_height).min(area.y + area.height);
            for y in first..last {
                let in_block = y - block_row * block_height;
                for (planes, column) in parts.iter().zip(columns.clone()) {
                    let left = column * block_width;
                    let (from, to) = (area.x.max(left), (area.x + area.width).min(left + block_width).min(image_width));
                    let part = from - area.x..to - area.x;
                    if ones_are_black.is_some() {
                        if in_block < planes[0].rows {
                            let bits = planes[0].data.get(in_block * planes[0].row_bytes..).unwrap_or(&[]);
                            sums.add_bits(bits, from - left, part);
                        }
                        continue;
                    }
                    let target = if shrink > 1 { &mut line } else { &mut rgba[row * out_width * 4..][..out_width * 4] };
                    reader.read(planes, in_block, from - left, &mut target[part.start * 4..part.end * 4]);
                }
                row += 1;
                if shrink == 1 {
                    continue;
                }
                if ones_are_black.is_none() {
                    sums.add_pixels(&line);
                }
                if row == area.height || (row + phase_y).is_multiple_of(shrink) {
                    let out = &mut rgba[(row - 1 + phase_y) / shrink * out_width * 4..][..out_width * 4];
                    match ones_are_black {
                        Some(ones_are_black) => sums.finish_bits(ones_are_black, out),
                        None => sums.finish_pixels(out),
                    }
                }
            }
        }
        let (width, height, rgba) = turned(out_width, out_height, rgba, orientation);
        Ok(Picture { width, height, rgba, damaged })
    }

    /// The values that are black and white, where the samples do not say it themselves.
    fn levels(&mut self, page: usize) -> Option<Levels> {
        if let Some(known) = self.pages[page].levels {
            return known;
        }
        let image = &self.pages[page].versions[0];
        let is_gray = matches!(image.color, Color::Gray { .. }) && image.samples == 1;
        let may_be_dim = image.bits == 16 && image.format == Format::Unsigned && is_gray;
        let levels = if matches!(image.color, Color::Palette(_)) {
            None
        } else if needs_levels(image) {
            image.range.or_else(|| self.measure(page)).map(|(low, high)| match image.format {
                Format::Float if low >= 0.0 && high <= 1.0 => Levels { low: 0.0, high: 1.0 },
                _ if low < high => Levels { low, high },
                _ => Levels { low: low - 1.0, high: low + 1.0 },
            })
        } else if may_be_dim {
            // Cameras of 10 or 12 bits write their values as 16 bits, which would be nearly black.
            let most = image.range.or_else(|| self.measure(page)).map_or(0, |(_, high)| high as u32);
            (1..4096).contains(&most).then(|| Levels { low: 0.0, high: ((most + 1).next_power_of_two() - 1) as f64 })
        } else {
            None
        };
        self.pages[page].levels = Some(levels);
        levels
    }

    /// The least and the greatest value of a page.
    fn measure(&self, page: usize) -> Option<(f64, f64)> {
        let image = &self.pages[page].versions[0];
        let (colors, samples) = (image.color_samples(), image.block_samples());
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let blocks = image.across * image.down * if image.planar { colors } else { 1 };
        for number in (0..blocks).step_by(blocks.div_ceil(MEASURED_BLOCKS)) {
            let block = image.block(&self.tiff, number);
            let visible = image.block_width.min(image.width - number % image.across * image.block_width);
            let rows = block.rows.min(image.height - number / image.across % image.down * image.block_height);
            for row in block.data.chunks_exact(block.row_bytes.max(1)).take(rows) {
                for index in (0..visible * samples).filter(|index| index % samples < colors) {
                    let value = value(image, self.tiff.big_endian, row, index);
                    if value.is_finite() && !image.no_data.is_some_and(|no_data| is_same(value, no_data)) {
                        (low, high) = (low.min(value), high.max(value));
                    }
                }
            }
        }
        (low <= high).then_some((low, high))
    }

    /// A strip or tile, unpacked now or kept from before.
    fn block(&mut self, key: [usize; 3]) -> Rc<Block> {
        if let Some(block) = self.kept.find(key) {
            return block;
        }
        let [page, version, number] = key;
        let block = Rc::new(self.pages[page].versions[version].block(&self.tiff, number));
        self.kept.add(key, block.clone());
        block
    }
}

/// Whether an image is a small version of a page, not of something else.
fn is_smaller(page: &Image, image: &Image) -> bool {
    let shape = |image: &Image| image.width as f64 / image.height as f64;
    image.width < page.width && (shape(image) / shape(page) - 1.0).abs() < 0.1
}

/// A text as JSON writes it.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
