//! Drawings of old files, which are kept as they are written until they are
//! painted, and the pictures that they use.

use crate::model::TextBox;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_drawing::data::Data;
use uniview_drawing::escher::PictureStore;

/// One shape, or a group of them.
#[derive(Debug, Default)]
pub struct OldShape {
    /// An `OfficeArtDgContainer` with nothing else in it.
    pub record: Vec<u8>,
    /// Where its pictures are, if they are not those of the document.
    pub pictures: Option<(usize, usize)>,
    /// The texts in it, by the number of their shape.
    pub texts: Vec<(u32, TextBox)>,
}

/// What the drawings of a document share.
pub struct OldPictures {
    all: Rc<PictureStore>,
    /// The bytes of pictures that the store only points to.
    pub stream: Rc<[u8]>,
    /// Pictures in the line, which bring their bytes along.
    data: Rc<[u8]>,
    own: RefCell<HashMap<usize, Rc<PictureStore>>>,
}

impl OldPictures {
    /// `group` is the content of the `OfficeArtDggContainer`.
    pub fn new(group: Data, stream: Rc<[u8]>, data: Rc<[u8]>) -> Self {
        OldPictures {
            all: Rc::new(PictureStore::read(group)),
            stream,
            data,
            own: RefCell::default(),
        }
    }

    pub fn store(&self, shape: &OldShape) -> Rc<PictureStore> {
        let Some((at, length)) = shape.pictures else { return self.all.clone() };
        let read = || {
            let pictures = Data(&self.data).part(at, length);
            Rc::new(PictureStore::read(Data(&record(0xF, 0xF001, pictures))))
        };
        self.own.borrow_mut().entry(at).or_insert_with(read).clone()
    }
}

/// A record of a drawing with the head that belongs to it.
pub fn record(head: u16, kind: u16, content: &[u8]) -> Vec<u8> {
    [&head.to_le_bytes()[..], &kind.to_le_bytes(), &(content.len() as u32).to_le_bytes(), content].concat()
}
