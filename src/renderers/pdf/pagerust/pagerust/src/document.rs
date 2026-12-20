//! A file that was opened, with everything that is kept between its pages.

use crate::links::{Link, LinkReader};
use crate::text::{TextRun, page_text};
use crate::{MAX_SIDE, SystemGlyphFn, RenderCache, RenderSettings, page_transform, render_into};
use kurbo::Affine;
use pagerust_interpret::InterpreterSettings;
use pagerust_interpret::pagerust_syntax::page::Page;
use pagerust_interpret::pagerust_syntax::{LoadPdfError, Pdf, PdfData, text_string};
use self_cell::self_cell;
use std::cell::OnceCell;
use vello_cpu::color::palette::css::WHITE;
use vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};

self_cell!(
    struct Opened {
        owner: Pdf,
        #[not_covariant]
        dependent: RenderCache,
    }
);

/// After so many pages that can't be read, the others are not looked at.
const PAGES_TO_TRY: usize = 20;

/// A PDF file that was opened. Fonts, glyphs and colours stay ready for the
/// next page.
pub struct Document {
    opened: Opened,
    settings: InterpreterSettings,
    links: OnceCell<LinkReader>,
}

/// The part of a page to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// Pixels per point.
    pub scale: f64,
    /// Where the part begins on the scaled page.
    pub left: f64,
    /// Where the part begins on the scaled page.
    pub top: f64,
    /// Pixels to draw.
    pub width: u16,
    /// Pixels to draw.
    pub height: u16,
}

impl Document {
    /// Open a file. Without a password, pass an empty one.
    pub fn open(
        data: impl Into<PdfData>,
        password: &str,
        settings: InterpreterSettings,
    ) -> Result<Self, LoadPdfError> {
        let pdf = Pdf::new_with_password(data, password)?;
        Ok(Self {
            opened: Opened::new(pdf, |_| RenderCache::new()),
            settings,
            links: OnceCell::new(),
        })
    }

    /// Let `draw` make the characters of fonts that are not in the file, and
    /// that the substitutes for them don't have, such as Chinese ones.
    pub fn set_system_glyphs(&mut self, draw: SystemGlyphFn) {
        self.opened
            .with_dependent_mut(|_, cache| cache.system_glyphs = Some(draw));
    }

    /// The file itself.
    pub fn pdf(&self) -> &Pdf {
        self.opened.borrow_owner()
    }

    /// Whether the file is so damaged that only blank pages are left of it.
    pub fn is_lost(&self) -> bool {
        // The first page that can be read ends this, usually the very first.
        let pages = &self.pdf().pages();
        !pages.is_empty() && pages.iter().take(PAGES_TO_TRY).all(Page::is_lost)
    }

    /// The size of every page in points, as it is shown.
    pub fn page_sizes(&self) -> impl Iterator<Item = (f32, f32)> {
        self.pdf().pages().iter().map(Page::render_dimensions)
    }

    /// The title, if the file has one.
    pub fn title(&self) -> Option<String> {
        self.pdf().metadata().title.as_deref().map(text_string)
    }

    /// The author, if the file names one.
    pub fn author(&self) -> Option<String> {
        self.pdf().metadata().author.as_deref().map(text_string)
    }

    /// Draw a part of a page on white paper. Nothing is drawn for a page that does not exist.
    pub fn draw(&self, page: usize, area: &Area, settings: &RenderSettings) -> Pixmap {
        let mut context = RenderContext::new(
            area.width.clamp(1, MAX_SIDE),
            area.height.clamp(1, MAX_SIDE),
        );
        self.opened.with_dependent(|pdf, cache| {
            if let Some(page) = pdf.pages().get(page) {
                let transform = Affine::translate((-area.left, -area.top))
                    * Affine::scale(area.scale)
                    * page_transform(page);
                render_into(page, cache, &self.settings, settings, &mut context, transform);
            }
        });
        context.flush();
        let mut pixmap = Pixmap::new(context.width(), context.height());
        context.render_with(
            &mut pixmap,
            &mut Resources::default(),
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        pixmap
    }

    /// The text of a page, with `scale` pixels per point.
    pub fn text(&self, page: usize, scale: f64) -> Vec<TextRun> {
        self.opened.with_dependent(|pdf, cache| {
            let page = pdf.pages().get(page);
            page.map_or_else(Vec::new, |page| page_text(page, cache, &self.settings, scale))
        })
    }

    /// The links of a page, with `scale` pixels per point.
    pub fn links(&self, page: usize, scale: f64) -> Vec<Link> {
        let pdf = self.pdf();
        let reader = self.links.get_or_init(|| LinkReader::new(pdf));
        reader.links(pdf, page, scale)
    }
}
