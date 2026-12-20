//! Reads `.doc` files of Word 97 to 2003 ([MS-DOC]), and the text of older ones.

mod file;
mod form;
#[cfg(test)]
mod maker;
mod older;
mod parts;
mod props;
mod reader;
#[cfg(test)]
mod sample;
mod shapes;
mod sprm;
mod table;
#[cfg(test)]
mod tests;
mod text;

use crate::document::Document;
use file::Streams;
use reader::{DocSource, Reader};
use uniview_cfb::CompoundFile;

const DAMAGED: &str = "[damaged] This document is damaged: the part with its text cannot be read.";

pub fn open(file: &CompoundFile<Vec<u8>>, password: Option<&str>) -> Result<Document, String> {
    let streams = Streams::open(file, password)?;
    if streams.is_old() {
        return Ok(older::open(&streams));
    }
    let fonts = parts::fonts(&streams);
    let styles = parts::styles(&streams, &fonts);
    let lists = parts::lists(&streams, &fonts);
    let settings = parts::settings(&streams);
    let (mut ends, sections): (Vec<usize>, Vec<_>) = parts::sections(&streams, &settings).into_iter().unzip();
    ends.pop();
    let reader = Reader::new(streams, fonts, styles.clone(), ends);
    if reader.text.units.is_empty() && reader.lengths.body > 1 {
        return Err(DAMAGED.into());
    }
    let mut document = Document::new(Box::new(DocSource::new(reader)));
    document.styles = styles;
    document.lists = lists;
    document.settings = settings;
    document.sections = sections;
    Ok(document)
}
