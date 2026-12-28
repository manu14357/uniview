//! Pictures: their size, and what a camera or scanner says of them (EXIF).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use exif::{In, Tag, Value as Field};

use super::{time_of, Groups};

const TITLE: &str = "Picture";

const TAGS: [(Tag, &str); 14] = [
    (Tag::ImageDescription, "Description"), (Tag::Artist, "Author"), (Tag::Copyright, "Copyright"), (Tag::Make, "Maker of the camera"), (Tag::Model, "Camera"),
    (Tag::LensModel, "Lens"), (Tag::DateTimeOriginal, "Taken"), (Tag::ExposureTime, "Exposure"), (Tag::FNumber, "Aperture"),
    (Tag::PhotographicSensitivity, "ISO"), (Tag::FocalLength, "Focal length"), (Tag::Software, "Program"), (Tag::XResolution, "Resolution"), (Tag::DateTime, "Last saved"),
];

pub fn read(path: &Path, groups: &mut Groups) -> Option<()> {
    let size = imagesize::size(path).ok();
    if let Some(size) = size {
        groups.add(TITLE, "Size", &format!("{} × {} pixels", size.width, size.height));
    }
    let data = exif::Reader::new().read_from_container(&mut BufReader::new(File::open(path).ok()?)).ok()?;
    for (tag, name) in TAGS {
        let Some(field) = data.get_field(tag, In::PRIMARY) else { continue };
        let text = match &field.value {
            Field::Ascii(texts) => texts.iter().map(|text| String::from_utf8_lossy(text).trim().to_string()).collect::<Vec<_>>().join(" "),
            _ => field.display_value().with_unit(&data).to_string(),
        };
        match time_of(&text).filter(|_| matches!(tag, Tag::DateTimeOriginal | Tag::DateTime)) {
            Some(at) => groups.time(TITLE, name, at),
            None => groups.add(TITLE, name, &text),
        }
    }
    let part = |tag, side| {
        let field = data.get_field(tag, In::PRIMARY)?;
        let Field::Rational(numbers) = &field.value else { return None };
        let [degrees, minutes, seconds] = numbers[..] else { return None };
        let value = degrees.to_f64() + minutes.to_f64() / 60.0 + seconds.to_f64() / 3600.0;
        let is_other = data.get_field(side, In::PRIMARY)?.display_value().to_string().starts_with(['S', 'W']);
        value.is_finite().then_some(if is_other { -value } else { value })
    };
    if let (Some(north), Some(east)) = (part(Tag::GPSLatitude, Tag::GPSLatitudeRef), part(Tag::GPSLongitude, Tag::GPSLongitudeRef)) {
        groups.add(TITLE, "Place", &format!("{north:.5}, {east:.5}"));
    }
    Some(())
}
