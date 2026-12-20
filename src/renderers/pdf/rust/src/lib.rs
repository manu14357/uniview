//! The bridge between pagerust and the PDF viewer of UniView.

mod system_glyph;

use js_sys::{Date, Float32Array, Function, Uint8ClampedArray};
use pagerust::pagerust_interpret::InterpreterSettings;
use pagerust::pagerust_syntax::{DecryptionError, LoadPdfError};
use pagerust::links::Target;
use pagerust::{Area, Document, RenderSettings};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use wasm_bindgen::prelude::*;

/// CSS pixels per point: the viewer shows a page at its printed size at 100 %.
const CSS_PIXELS: f64 = 96.0 / 72.0;

/// How long to work on one page. What is not drawn by then is left out, so
/// that a file can't keep the engine busy forever.
const PATIENCE_MS: f64 = 5000.0;

/// A PDF file that was opened.
#[wasm_bindgen]
pub struct PdfDocument {
    document: Document,
    deadline: Arc<Deadline>,
}

/// When to give up the page that is being worked on, in milliseconds since 1970.
#[derive(Default)]
struct Deadline(AtomicU64);

impl Deadline {
    fn start(&self) {
        self.0.store((Date::now() + PATIENCE_MS) as u64, Relaxed);
    }

    fn passed(&self) -> bool {
        Date::now() as u64 > self.0.load(Relaxed)
    }
}

#[wasm_bindgen]
impl PdfDocument {
    /// Open a file; `password` is empty when the reader was not asked for one.
    /// `system_glyph` is the function of `systemGlyph.ts`.
    #[wasm_bindgen(constructor)]
    pub fn new(
        data: Vec<u8>,
        password: &str,
        system_glyph: Option<Function>,
    ) -> Result<PdfDocument, String> {
        let deadline = Arc::new(Deadline::default());
        let settings = InterpreterSettings {
            should_stop: Arc::new({
                let deadline = deadline.clone();
                move || deadline.passed()
            }),
            ..InterpreterSettings::default()
        };
        let mut document = Document::open(data, password, settings)
            .map_err(|error| refusal(error).to_string())?;
        if document.pdf().pages().is_empty() {
            return Err("[empty] This PDF has no pages.".into());
        }
        if document.is_lost() {
            return Err(refusal(LoadPdfError::Invalid).into());
        }
        if let Some(function) = system_glyph {
            document.set_system_glyphs(Rc::new(move |glyph, matrix| {
                system_glyph::draw(&function, glyph, matrix)
            }));
        }
        Ok(Self { document, deadline })
    }

    /// Width and height of every page in CSS pixels, one after the other.
    pub fn sizes(&self) -> Float32Array {
        let sizes: Vec<f32> = self
            .document
            .page_sizes()
            .flat_map(|(width, height)| [width, height])
            .map(|length| (f64::from(length) * CSS_PIXELS) as f32)
            .collect();
        Float32Array::from(sizes.as_slice())
    }

    pub fn title(&self) -> Option<String> {
        self.document.title()
    }

    pub fn author(&self) -> Option<String> {
        self.document.author()
    }

    /// Draw a part of a page as RGBA; `scale` is in pixels per CSS pixel.
    pub fn draw(
        &self,
        page: usize,
        scale: f64,
        left: f64,
        top: f64,
        width: u16,
        height: u16,
    ) -> Uint8ClampedArray {
        let area = Area {
            scale: scale * CSS_PIXELS,
            left,
            top,
            width,
            height,
        };
        self.deadline.start();
        let pixmap = self.document.draw(page, &area, &RenderSettings::default());
        Uint8ClampedArray::from(pixmap.data_as_u8_slice())
    }

    pub fn text(&self, page: usize) -> PageText {
        self.deadline.start();
        let runs = self.document.text(page, CSS_PIXELS);
        let mut text = String::new();
        let mut places = Vec::with_capacity(runs.len() * 6);
        for run in runs {
            text.push_str(&run.text);
            text.push('\0');
            places.extend([
                run.origin.x as f32,
                run.origin.y as f32,
                run.width as f32,
                run.height as f32,
                run.angle as f32,
                f32::from(u8::from(run.rtl)),
            ]);
        }
        PageText { text, places }
    }

    pub fn links(&self, page: usize) -> PageLinks {
        let mut addresses = String::new();
        let mut places = vec![];
        for link in self.document.links(page, CSS_PIXELS) {
            let (index, y) = match link.target {
                Target::Address(address) => {
                    addresses.push_str(&address.replace('\0', ""));
                    (-1.0, 0.0)
                }
                Target::Page { index, y } => (index as f32, y.unwrap_or(0.0) as f32),
            };
            addresses.push('\0');
            let area = link.area;
            let size = [area.x0, area.y0, area.width(), area.height()];
            places.extend(size.map(|length| length as f32));
            places.extend([index, y]);
        }
        PageLinks { addresses, places }
    }
}

/// The text of a page: what every run says, and where it is.
#[wasm_bindgen]
pub struct PageText {
    text: String,
    places: Vec<f32>,
}

#[wasm_bindgen]
impl PageText {
    /// The runs, each with a NUL after it.
    pub fn text(&self) -> String {
        self.text.clone()
    }

    /// For every run: x, y, width, height, angle, and 1 if it runs from right to left.
    pub fn places(&self) -> Float32Array {
        Float32Array::from(self.places.as_slice())
    }
}

/// The links of a page.
#[wasm_bindgen]
pub struct PageLinks {
    addresses: String,
    places: Vec<f32>,
}

#[wasm_bindgen]
impl PageLinks {
    /// The address of every link, with a NUL after it; empty for a place in the document.
    pub fn addresses(&self) -> String {
        self.addresses.clone()
    }

    /// For every link: x, y, width, height, the page it leads to or -1, and how far down there.
    pub fn places(&self) -> Float32Array {
        Float32Array::from(self.places.as_slice())
    }
}

/// What to tell the reader about a file that does not open; see `engineServe.ts` for the codes.
fn refusal(error: LoadPdfError) -> &'static str {
    match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => {
            "[password] This PDF is password protected."
        }
        LoadPdfError::Decryption(DecryptionError::UnsupportedAlgorithm) => {
            "[unsupported] This PDF is protected in a way that UniView cannot open. Ask its sender for a copy without protection."
        }
        LoadPdfError::Decryption(DecryptionError::InvalidEncryption) | LoadPdfError::Invalid => {
            "[damaged] This PDF is damaged or not a PDF file. Ask for a new copy, or download the file again."
        }
    }
}
