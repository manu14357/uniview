//! Files that ask for far too much, and files that were damaged at random:
//! they must not take long, fill the memory or fail in another way.

mod common;

use common::{one_page, path, settings, stream};
use pagerust::pagerust_interpret::InterpreterSettings;
use pagerust::{Area, Document, RenderSettings};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// What one file may take. Much more than it needs, for slow and busy computers.
const PATIENCE: Duration = Duration::from_secs(20);

/// Settings that give a page the given time.
fn within(time: Duration) -> (InterpreterSettings, Arc<AtomicU64>) {
    let now = || START.elapsed().as_millis() as u64;
    let started = Arc::new(AtomicU64::new(now()));
    let settings = InterpreterSettings {
        should_stop: Arc::new({
            let started = started.clone();
            move || now() > started.load(Ordering::Relaxed) + time.as_millis() as u64
        }),
        ..settings()
    };
    (settings, started)
}

/// Open a file, draw its first page and read its text. Returns the picture.
fn show(file: Vec<u8>) -> Option<Vec<u8>> {
    let time = Duration::from_millis(500);
    let (settings, started) = within(time);
    let document = Document::open(file, "", settings).ok()?;
    let area = Area { scale: 1.0, left: 0.0, top: 0.0, width: 200, height: 100 };
    started.store(START.elapsed().as_millis() as u64, Ordering::Relaxed);
    let picture = document.draw(0, &area, &RenderSettings::default());
    started.store(START.elapsed().as_millis() as u64, Ordering::Relaxed);
    document.text(0, 1.0);
    document.links(0, 1.0);
    Some(picture.data_as_u8_slice().to_vec())
}

/// The colour of a point of a page that must be there soon.
fn colour_soon(file: Vec<u8>, x: usize, y: usize) -> [u8; 4] {
    let start = Instant::now();
    let picture = show(file).expect("the file opens");
    assert!(start.elapsed() < PATIENCE, "took {:?}", start.elapsed());
    picture[(y * 200 + x) * 4..][..4].try_into().unwrap()
}

const GREEN: [u8; 4] = [0, 255, 0, 255];
const GREEN_CORNER: &str = "q [] 0 d 0 1 0 rg 0 0 20 20 re f Q";

#[test]
fn a_dashed_line_of_endless_length() {
    for line in [
        "[3 2] 0 d 10 50 m 10 2147483647 l S",
        "[3 2] 0 d 10 50 m 99999999999999999999 99999999999999999999 l S",
        "[3 2] 4294967296 d 10 50 m 100 50 l S",
        "[3 2] -4294967296 d 10 50 m 100 50 l S",
        "[0 0] 0 d 10 50 m 100 50 l S",
        "[0.00001] 0 d 10 50 m 100 50 l S",
        "[99999999999999999999 1] 99999999999999999999 d 10 50 m 100 50 l S",
    ] {
        let page = format!("{line} {GREEN_CORNER}");
        assert_eq!(colour_soon(one_page(&page, "", &[]), 10, 90), GREEN, "{line}");
    }
}

#[test]
fn dashes_start_where_the_offset_says() {
    // One and a half periods of an odd pattern: a gap, then a dash.
    let line = "10 w 0 0 1 RG [20] 30 d 0 50 m 200 50 l S";
    let picture = show(one_page(line, "", &[])).unwrap();
    let at = |x: usize| picture[(50 * 200 + x) * 4];
    assert_eq!([at(5), at(15), at(25), at(35)], [255, 0, 0, 255]);
}

#[test]
fn a_pattern_with_a_huge_cell() {
    for cell in [
        "/BBox [0 0 20 99999999] /XStep 20 /YStep 20",
        "/BBox [4294967296 0 20 20] /XStep 20 /YStep 20",
        "/BBox [-999999999 -999999999 999999999 999999999] /XStep 0.001 /YStep 0.001",
        "/BBox [0 0 20 20] /XStep 0.0000000001 /YStep 99999999999999999999",
        "/BBox [0 0 20 20] /XStep 30 /YStep 20 /Matrix [0.0075 0 2147483647 -0.0075 0 150]",
        "/BBox [0 0 2000 2000] /XStep 3000 /YStep 2000 /Matrix [0.0075 0 2147483647 -0.0075 0 150]",
        "/BBox [0 0 20 20] /XStep 20 /YStep 20 /Matrix [1 0 0 1 2147483647 -2147483647]",
        "/BBox [0 0 20 20] /XStep 20 /YStep 20 /Matrix [99999 0 0 99999 0 0]",
    ] {
        let dict = format!("/PatternType 1 /PaintType 1 /TilingType 1 /Resources << >> {cell}");
        let pattern = stream(&dict, "1 0 0 rg 0 0 10 10 re f");
        let resources = "/Resources << /Pattern << /P 6 0 R >> >>";
        let page = format!("/Pattern cs /P scn 0 0 200 100 re f {GREEN_CORNER}");
        assert_eq!(colour_soon(one_page(&page, resources, &[&pattern]), 10, 90), GREEN, "{cell}");
    }
}

#[test]
fn forms_that_draw_each_other_again_and_again() {
    // Ten times each other, down to the deepest level: 10^50 times.
    let form = |other: u32| {
        let dict = format!(
            "/Type /XObject /Subtype /Form /BBox [0 0 200 100] /Resources << /XObject << /F {other} 0 R >> >>"
        );
        stream(&dict, &"/F Do ".repeat(10))
    };
    let resources = "/Resources << /XObject << /F 6 0 R >> >>";
    let page = format!("{GREEN_CORNER} /F Do");
    let file = one_page(&page, resources, &[&form(7), &form(6)]);
    assert_eq!(colour_soon(file, 10, 90), GREEN);
}

#[test]
fn what_is_drawn_until_the_time_is_up_is_shown() {
    let page = GREEN_CORNER.to_string() + &" 100 50 m 120 60 l 110 70 l f".repeat(50_000);
    let (settings, _) = within(Duration::ZERO);
    std::thread::sleep(Duration::from_millis(2));
    let document = Document::open(one_page(&page, "", &[]), "", settings).unwrap();
    let area = Area { scale: 1.0, left: 0.0, top: 0.0, width: 200, height: 100 };
    // No time at all: a white page, not a failure.
    let picture = document.draw(0, &area, &RenderSettings::default());
    assert!(picture.data_as_u8_slice().iter().all(|value| *value == 255));
}

/// Deflated zeros: every 13 bits repeat the byte before them 258 times.
fn deflated_zeros(len: usize) -> Vec<u8> {
    let mut bits = vec![];
    let mut push = |value: u32, count: u32| bits.extend((0..count).rev().map(|i| value >> i & 1 != 0));
    push(0b110, 3); // the last block, with fixed codes
    push(0b0011_0000, 8); // a zero
    for _ in 0..len / 258 {
        push(0b1100_0101, 8); // 258 bytes
        push(0, 5); // from one byte before
    }
    push(0, 7); // the end
    bits.chunks(8).map(|byte| byte.iter().rev().fold(0, |sum, bit| sum << 1 | u8::from(*bit))).collect()
}

/// A file with a stream of bytes as object 6.
fn with_stream(page: &str, entries: &str, dict: &str, data: &[u8]) -> Vec<u8> {
    let marker = "@DATA@";
    let object = format!("<< {dict} /Length {} >>\nstream\n{marker}\nendstream", data.len());
    let file = one_page(page, entries, &[&object]);
    let at = file.windows(marker.len()).position(|part| part == marker.as_bytes()).unwrap();
    [&file[..at], data, &file[at + marker.len()..]].concat()
}

#[test]
fn a_small_file_that_unpacks_to_gigabytes() {
    let page = format!("200 0 0 100 0 0 cm /I Do 0.005 0 0 0.01 0 0 cm {GREEN_CORNER}");
    let resources = "/Resources << /XObject << /I 6 0 R >> >>";
    let dict = "/Type /XObject /Subtype /Image /Width 60000 /Height 60000 /BitsPerComponent 8 /ColorSpace /DeviceGray /Filter /FlateDecode";
    let file = with_stream(&page, resources, dict, &deflated_zeros(3_600_000_000));
    assert!(file.len() < 30_000_000);
    assert_eq!(colour_soon(file, 10, 90), GREEN);
}

#[test]
fn pictures_that_claim_to_be_huge() {
    let page = format!("q 200 0 0 100 0 0 cm /I Do Q {GREEN_CORNER}");
    let resources = "/Resources << /XObject << /I 6 0 R >> >>";
    for size in ["/Width 4294967295 /Height 4294967295", "/Width 2 /Height 4000000000", "/Width 4000000000 /Height 2", "/Width 99999999 /Height 8"] {
        for kind in [
            "/BitsPerComponent 8 /ColorSpace /DeviceRGB",
            "/BitsPerComponent 1 /ColorSpace /DeviceGray",
            "/BitsPerComponent 4 /ColorSpace /DeviceCMYK",
            "/BitsPerComponent 16 /ColorSpace /DeviceRGB",
            "/BitsPerComponent 1 /ImageMask true",
            "/BitsPerComponent 2 /ColorSpace [/Indexed /DeviceRGB 1 <000000FFFFFF>]",
            "/BitsPerComponent 1 /ColorSpace /DeviceGray /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 4000000000 >>",
            "/BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /FlateDecode /DecodeParms << /Predictor 15 /Columns 4000000000 /Colors 4000000000 >>",
            "/BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /RunLengthDecode",
            "/BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /LZWDecode",
        ] {
            let dict = format!("/Type /XObject /Subtype /Image {size} {kind}");
            let file = with_stream(&page, resources, &dict, &[0x5A; 64]);
            assert_eq!(colour_soon(file, 10, 90), GREEN, "{size} {kind}");
        }
    }
}

/// Canvases end at 65,535 pixels a side.
#[test]
fn pictures_with_more_pixels_in_a_row_than_a_canvas() {
    let resources = "/Resources << /XObject << /I 6 0 R >> /Font << /F 7 0 R >> >>";
    for (width, height, matrix) in [
        (65_536, 2, "70000 0 0 100 0 0"),
        (200_000, 2, "200000 0 0 100 0 0"),
        (65_534, 2, "70000 0 0 100 0 0"),
        (2, 65_536, "200 0 0 70000 0 0"),
        // Much wider than its pixels, and a little lower.
        (100, 30_000, "90000 0 0 29000 0 0"),
    ] {
        for kind in [
            "/BitsPerComponent 1 /ImageMask true /Decode [0 1]",
            "/BitsPerComponent 1 /ColorSpace /DeviceGray",
            "/BitsPerComponent 1 /ColorSpace [/Indexed /DeviceRGB 1 <0000FFFFFFFF>]",
        ] {
            let dict = format!("/Type /XObject /Subtype /Image /Width {width} /Height {height} {kind}");
            // A mask paints where its bits are 0, and that is black for the others.
            let data = vec![0; 400_000];
            let page = format!("q {matrix} cm /I Do Q {GREEN_CORNER}");
            let file = with_stream(&page, resources, &dict, &data);
            assert_eq!(colour_soon(file.clone(), 10, 90), GREEN, "{width} x {height} {kind}");
            assert_ne!(colour_soon(file, 100, 50), [255; 4], "{width} x {height} {kind}");
        }
    }
}

#[test]
fn a_picture_with_less_data_than_it_claims_shows_what_is_there() {
    let page = "200 0 0 100 0 0 cm /I Do";
    let resources = "/Resources << /XObject << /I 6 0 R >> >>";
    let dict = "/Type /XObject /Subtype /Image /Width 2 /Height 4 /BitsPerComponent 8 /ColorSpace /DeviceGray";
    let picture = show(with_stream(page, resources, dict, &[9; 4])).unwrap();
    let at = |y: usize| picture[(y * 200 + 100) * 4];
    assert_eq!([at(10), at(40), at(60), at(90)], [9, 9, 255, 255]);
}

/// Numbers that look random, and are the same every time.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end.max(1) as u64) as usize
    }
}

/// Damage a file in one of the ways that happen, or that somebody would try.
fn damage(file: &mut Vec<u8>, random: &mut Random) {
    let at = random.below(file.len());
    let len = random.below(1000).min(file.len() - at);
    match random.below(5) {
        0 => file.truncate(at),
        1 => {
            for _ in 0..=random.below(20) {
                let i = random.below(file.len());
                file[i] = random.below(256) as u8;
            }
        }
        2 => {
            file.drain(at..at + len);
        }
        3 => {
            let copy = file[at..at + len].to_vec();
            let to = random.below(file.len());
            file.splice(to..to, copy);
        }
        _ => {
            for _ in 0..=random.below(4) {
                let from = random.below(file.len());
                let Some(i) = file[from..].iter().position(u8::is_ascii_digit) else { continue };
                let start = from + i;
                let digits = file[start..].iter().take_while(|b| b.is_ascii_digit()).count();
                let number = ["0", "-1", "99999999", "2147483647", "65536", "1e9", "0.00001", "4294967296"]
                    [random.below(8)];
                file.splice(start..start + digits, number.bytes());
            }
        }
    }
}

/// Our own small files and those of old bugs, each damaged in other ways.
#[test]
fn damaged_files() {
    let mut files = vec![];
    for folder in ["pdfs/custom", "pdfs/load"] {
        files.extend(std::fs::read_dir(path(folder)).unwrap().map(|entry| entry.unwrap().path()));
    }
    files.retain(|file| {
        file.extension().is_some_and(|e| e == "pdf") && file.metadata().unwrap().len() < 24_000
    });
    files.sort();
    let mut random = Random(0x5EED);
    let mut opened = 0;
    for name in &files {
        let file = std::fs::read(name).unwrap();
        if file.is_empty() {
            continue;
        }
        for _ in 0..3 {
            let seed = random.0;
            let mut damaged = file.clone();
            damage(&mut damaged, &mut random);
            let start = Instant::now();
            opened += usize::from(show(damaged).is_some());
            assert!(start.elapsed() < PATIENCE, "{} with {seed:#x} took {:?}", name.display(), start.elapsed());
        }
    }
    assert!(opened > files.len(), "only {opened} of {} damaged files open", files.len() * 3);
}

#[test]
fn a_file_cut_off_anywhere() {
    let file = one_page(GREEN_CORNER, "", &[]);
    let opened = (0..file.len()).filter(|end| show(file[..*end].to_vec()).is_some()).count();
    // The pages are lost with their first objects, not with the table at the end.
    assert!(opened > 100, "only {opened} of {} open", file.len());
}
