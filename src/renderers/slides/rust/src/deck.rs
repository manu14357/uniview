//! An open presentation, whatever kind of file it came from.

use uniview_cfb::{decrypt_office, is_compound_file, CompoundFile, Kind};
use uniview_drawing::media::PictureFile;
use uniview_drawing::Encoded;
use uniview_opc::{self as opc, Package};
use uniview_text::Fonts;

use crate::ppt::Ppt;
use crate::pptx::Pptx;

/// What the page needs to know before the first slide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// Number of slides.
    pub slides: usize,
    /// In CSS pixels at 100 %.
    pub width: f32,
    pub height: f32,
    pub title: String,
    pub author: String,
}

pub enum Deck {
    Pptx(Box<Pptx>),
    Ppt(Box<Ppt>),
}

const OTHER_KIND: &str =
    "[unsupported] This file is not a presentation, although its name says so. Rename it to what it is, and open it again.";

impl Deck {
    /// Open a file. Errors are `[code] Message for a person.`
    pub fn open(bytes: Vec<u8>, password: Option<&str>) -> Result<Self, String> {
        if is_compound_file(&bytes) {
            return Self::open_compound(bytes, password);
        }
        let package = Package::open(bytes)?;
        match package.kind() {
            Some(opc::Kind::Slides) | None => Ok(Self::Pptx(Box::new(Pptx::open(package)?))),
            Some(_) => Err(OTHER_KIND.into()),
        }
    }

    fn open_compound(bytes: Vec<u8>, password: Option<&str>) -> Result<Self, String> {
        let file = CompoundFile::open(bytes).map_err(|error| error.to_string())?;
        match Kind::of(&file) {
            Kind::Protected => {
                let open = decrypt_office(&file, password).map_err(|error| error.to_string())?;
                Self::open(open, None)
            }
            Kind::PowerPoint => Ok(Self::Ppt(Box::new(Ppt::open(&file, password)?))),
            Kind::RightsManaged => {
                Err("[unsupported] This file is protected by the rights management of an organisation. Open it in PowerPoint.".into())
            }
            _ => Err(Ppt::too_old(&file).unwrap_or_else(|| OTHER_KIND.into())),
        }
    }

    pub fn info(&self) -> Info {
        match self {
            Self::Pptx(deck) => deck.info(),
            Self::Ppt(deck) => deck.info(),
        }
    }

    /// Everything on one slide, ready to be painted. A slide that cannot be
    /// read is empty.
    pub fn slide(&self, index: usize, fonts: &mut Fonts) -> Encoded {
        match self {
            Self::Pptx(deck) => deck.slide(index, fonts).finish(),
            Self::Ppt(deck) => deck.slide(index, fonts).finish(),
        }
    }

    /// What the speaker wrote about a slide.
    pub fn notes(&self, index: usize) -> String {
        match self {
            Self::Pptx(deck) => deck.notes(index),
            Self::Ppt(deck) => deck.notes(index),
        }
    }

    pub fn picture(&self, number: u32) -> Option<PictureFile<'_>> {
        match self {
            Self::Pptx(deck) => deck.picture(number),
            Self::Ppt(deck) => deck.picture(number),
        }
    }
}

/// Text without characters that XML would not allow either.
pub(crate) fn tidy(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}
