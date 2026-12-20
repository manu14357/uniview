//! How close the pages are to those of the program that saved each file, and
//! how long they take: `cargo run --release --example measure -- <files or folders>`.
//! With `--breaks` first, also how many lines each page is off.

mod installed;

use installed::Installed;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::Instant;
use uniview_text::Fonts;
use uniview_word::WordFile;

const ENDINGS: [&str; 7] = ["docx", "docm", "dotx", "dotm", "doc", "dot", "rtf"];

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let mut entries: Vec<_> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        entries.sort();
        entries.iter().for_each(|entry| collect(entry, files));
    } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str())) {
        files.push(path.to_path_buf());
    }
}

fn main() {
    let mut files = Vec::new();
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let with_breaks = arguments.first().is_some_and(|first| first == "--breaks");
    if with_breaks {
        arguments.remove(0);
    }
    arguments.iter().for_each(|argument| collect(Path::new(argument), &mut files));
    let mut fonts = Fonts::new(Box::new(Installed::new()));
    let (mut opened, mut refused, mut panicked) = (0, 0, 0);
    let (mut same, mut counted, mut hits, mut breaks) = (0, 0, 0, 0);
    for path in files {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let start = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut file = WordFile::open(bytes, None)?;
            file.next_page(&mut fonts);
            let first = file.draw(0, &mut fonts);
            let shown = start.elapsed();
            while file.next_page(&mut fonts) {}
            let laid_out = start.elapsed();
            let words: usize = (1..file.page_count()).map(|i| file.draw(i, &mut fonts).words.len()).sum();
            Ok::<_, String>((file, shown, laid_out, start.elapsed(), words + first.words.len()))
        }));
        match result {
            Err(_) => {
                panicked += 1;
                println!("PANIC    {name}");
                fonts = Fonts::new(Box::new(Installed::new()));
            }
            Ok(Err(message)) => {
                refused += 1;
                println!("refused  {name}: {message}");
            }
            Ok(Ok((mut file, shown, laid_out, drawn, words))) => {
                opened += 1;
                let pages = file.page_count();
                let found = file.saved_breaks();
                let hit = found.iter().filter(|found| found.above == 0).count();
                hits += hit;
                breaks += found.len();
                if let Some(saved) = file.saved_pages() {
                    counted += 1;
                    same += usize::from(saved as usize == pages);
                }
                println!(
                    "{pages:4} of {:4}  breaks {hit:3}/{:<3}  {:7.1} {:7.1} {:7.1} ms  {words:8} words  {name}",
                    file.saved_pages().map_or("?".into(), |pages| pages.to_string()),
                    found.len(),
                    shown.as_secs_f64() * 1000.0,
                    laid_out.as_secs_f64() * 1000.0,
                    drawn.as_secs_f64() * 1000.0,
                );
                for page in (0..pages).filter(|_| with_breaks) {
                    let text = file.draw(page, &mut fonts).text.replace('\n', "|");
                    println!("      page {:3} starts {}", page + 1, text.chars().take(90).collect::<String>());
                }
                for found in found.iter().filter(|_| with_breaks) {
                    println!("      page {:3}: {:3} lines above, {:3} below", found.page + 1, found.above, found.below);
                }
            }
        }
    }
    println!("{opened} opened, {refused} refused, {panicked} panicked; pages right {same} of {counted}; breaks {hits} of {breaks}");
}
