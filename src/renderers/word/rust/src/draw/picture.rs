//! Pictures, also those made of drawing commands.

use super::Canvas;
use crate::document::Document;
use crate::model::Picture;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_drawing::list::{Image, Rule};
use uniview_drawing::media::{probe, Media, PictureKind};
use uniview_drawing::metafile::Metafile;
use uniview_drawing::{Matrix, Path, PictureEffect, Rect};

/// The pictures of a document that were drawn so far.
#[derive(Default)]
pub struct Pictures {
    pub media: Media,
    /// What each picture is that is not in a package, by its name.
    known: HashMap<Rc<str>, Option<Shown>>,
}

#[derive(Clone)]
enum Shown {
    /// The number that the page asks for.
    Picture(u32),
    Drawing(Rc<Metafile>),
}

impl Pictures {
    fn get(&mut self, document: &Document, name: &Rc<str>) -> Option<Shown> {
        if let Some(known) = self.known.get(name) {
            return known.clone();
        }
        let found = self.find(document, name);
        self.known.insert(name.clone(), found.clone());
        found
    }

    fn find(&self, document: &Document, name: &Rc<str>) -> Option<Shown> {
        if let Some(package) = document.package() {
            if !package.contains(name) {
                return None;
            }
            return match self.media.info(package, name).kind {
                PictureKind::Emf | PictureKind::Wmf => self.media.metafile(package, name).map(Shown::Drawing),
                _ => Some(Shown::Picture(self.media.part(name))),
            };
        }
        let bytes = document.picture(name)?;
        match probe(&bytes).kind {
            PictureKind::Emf | PictureKind::Wmf => Metafile::read(&bytes, &self.media).map(|m| Shown::Drawing(Rc::new(m))),
            _ => Some(Shown::Picture(self.media.bytes(bytes))),
        }
    }
}

impl Canvas<'_> {
    pub(super) fn picture(&mut self, picture: &Picture, rect: Rect) {
        let Some(shown) = self.shared.pictures.get(&self.layouter.document, &picture.source) else { return };
        if rect.is_empty() {
            return;
        }
        let crop = picture.crop;
        let part = Rect::new(crop.left, crop.top, 1.0 - crop.left - crop.right, 1.0 - crop.top - crop.bottom);
        let part = if part.width < 0.001 || part.height < 0.001 { Rect::new(0.0, 0.0, 1.0, 1.0) } else { part };
        let turned = picture.rotation != 0.0 || picture.flip_h || picture.flip_v;
        self.list.save();
        if turned {
            self.list.transform(Matrix::turned(rect.center(), picture.rotation, picture.flip_h, picture.flip_v));
        }
        match shown {
            Shown::Picture(number) => {
                let effects = if picture.gray { vec![PictureEffect::Gray] } else { Vec::new() };
                self.list.image(&Image { picture: number, part, to: rect, opacity: 1.0, effects });
            }
            Shown::Drawing(drawing) => {
                let (width, height) = (rect.width / part.width, rect.height / part.height);
                let whole = Rect::new(rect.x - part.x * width, rect.y - part.y * height, width, height);
                self.list.clip(&Path::rect(rect), Rule::EvenOdd);
                self.list.transform(Matrix::fit(Rect::new(0.0, 0.0, drawing.width, drawing.height), whole));
                self.list.append(&drawing.list);
            }
        }
        self.list.restore();
    }
}
