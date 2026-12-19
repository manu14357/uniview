//! Draws the pages listed in `pages.json` and compares them with `pages.lock`.
//!
//! The lock file holds a hash and a coarse picture of every page. A page whose
//! hash differs still passes while its coarse picture is the same: another
//! processor rounds some pixels differently. To accept changes on purpose, run
//! with `PAGERUST_ACCEPT=1`, and look at the pages it lists: they are written
//! to `target/pages`.

mod common;

use common::{path, read, settings};
use pagerust::vello_cpu::Pixmap;
use pagerust::{RenderSettings, render_pdf};
use pagerust_syntax::Pdf;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const COLUMNS: usize = 12;
const ROWS: usize = 16;
/// How far the average brightness of a cell of the coarse picture may be off, of 255.
const CELL_TOLERANCE: u8 = 1;

#[test]
fn pages() {
    let entries: Vec<Value> = serde_json::from_slice(&read("pages.json")).unwrap();
    let locked = std::fs::read_to_string(path("pages.lock")).unwrap_or_default();
    let locked: BTreeMap<&str, (&str, &str)> = locked
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            Some((parts.next()?, (parts.next()?, parts.next()?)))
        })
        .collect();

    let next = AtomicUsize::new(0);
    let drawn = Mutex::new(BTreeMap::new());
    let failures = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) {
            scope.spawn(|| {
                while let Some(entry) = entries.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let name = entry["name"].as_str().unwrap();
                    let pages = catch_unwind(AssertUnwindSafe(|| draw(entry)))
                        .unwrap_or_else(|_| Err("panicked".into()));
                    match pages {
                        Ok(pages) => {
                            for (index, pixmap) in pages.iter().enumerate() {
                                let key = format!("{name}/{index}");
                                let page = (hash(pixmap), coarse(pixmap));
                                if !matches(&page, locked.get(key.as_str()).copied()) {
                                    save(&key, pixmap);
                                    failures.lock().unwrap().push(format!("{key} changed"));
                                }
                                drawn.lock().unwrap().insert(key, page);
                            }
                        }
                        Err(err) => failures.lock().unwrap().push(format!("{name}: {err}")),
                    }
                }
            });
        }
    });

    let drawn = drawn.into_inner().unwrap();
    let mut failures = failures.into_inner().unwrap();
    for key in locked.keys().filter(|key| !drawn.contains_key(**key)) {
        failures.push(format!("{key} is missing"));
    }
    failures.sort();
    if std::env::var_os("PAGERUST_ACCEPT").is_some() {
        let lock = drawn.iter().fold(String::new(), |mut out, (key, page)| {
            writeln!(out, "{key} {} {}", page.0, page.1).unwrap();
            out
        });
        std::fs::write(path("pages.lock"), lock).unwrap();
        println!("accepted:\n{}", failures.join("\n"));
        return;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn draw(entry: &Value) -> Result<Vec<Pixmap>, String> {
    let password = entry["password"].as_str().unwrap_or_default();
    let pdf = Pdf::new_with_password(read(entry["file"].as_str().unwrap()), password)
        .map_err(|err| format!("couldn't be opened: {err:?}"))?;
    let page = |key: &str| entry[key].as_u64().map(|page| page as usize);
    let range = page("first_page").unwrap_or(0)..=page("last_page").unwrap_or(usize::MAX);
    let render_settings = RenderSettings {
        aliasing_threshold: entry["aliasing_threshold"].as_u64().map(|t| t as u8),
        ..Default::default()
    };
    render_pdf(&pdf, 1.0, settings(), &render_settings, Some(range)).ok_or("has no pages".into())
}

fn matches(page: &(String, String), locked: Option<(&str, &str)>) -> bool {
    let Some((hash, coarse)) = locked else {
        return false;
    };
    let cells = |text: &str| -> Vec<u8> {
        (0..text.len() / 2)
            .filter_map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok())
            .collect()
    };
    page.0 == hash
        || (page.1.len() == coarse.len()
            && cells(&page.1)
                .iter()
                .zip(cells(coarse))
                .all(|(a, b)| a.abs_diff(b) <= CELL_TOLERANCE))
}

fn hash(pixmap: &Pixmap) -> String {
    let mut hasher = Sha256::new();
    hasher.update(u32::from(pixmap.width()).to_le_bytes());
    hasher.update(u32::from(pixmap.height()).to_le_bytes());
    hasher.update(pixmap.data_as_u8_slice());
    hex(&hasher.finalize()[..16])
}

/// The average brightness of the cells of a coarse grid.
fn coarse(pixmap: &Pixmap) -> String {
    let (width, height) = (usize::from(pixmap.width()), usize::from(pixmap.height()));
    let mut sums = [(0_u64, 0_u64); COLUMNS * ROWS];
    for (index, pixel) in pixmap
        .data_as_u8_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
    {
        let (x, y) = (index % width, index / width);
        let cell = &mut sums[y * ROWS / height * COLUMNS + x * COLUMNS / width];
        cell.0 += pixel[..3].iter().map(|c| u64::from(*c)).sum::<u64>();
        cell.1 += 3;
    }
    hex(&sums.map(|(sum, count)| (sum / count.max(1)) as u8))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        write!(out, "{byte:02x}").unwrap();
        out
    })
}

fn save(key: &str, pixmap: &Pixmap) {
    let folder = path("../target/pages");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{}.png", key.replace('/', "_")));
    let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let image = image::RgbaImage::from_raw(width, height, pixmap.data_as_u8_slice().to_vec());
    image.unwrap().save(file).unwrap();
}
