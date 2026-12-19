//! Document properties: the streams `\5SummaryInformation` and
//! `\5DocumentSummaryInformation`.

use crate::container::{u16_at, u32_at};
use crate::{text, CompoundFile};

/// More than the properties of any real document; the rest is not read.
const MAX_PROPERTIES: usize = 4096;
/// Longest text taken from a property, in bytes.
const MAX_TEXT: usize = 1 << 16;

/// Title, author and the like. Empty texts are left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Properties {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub keywords: Option<String>,
    pub comments: Option<String>,
    pub last_author: Option<String>,
    pub application: Option<String>,
    pub company: Option<String>,
    pub category: Option<String>,
    /// Windows file times: 100 ns since 1601.
    pub created: Option<u64>,
    pub modified: Option<u64>,
    /// Pages as the program counted them when it saved the file.
    pub pages: Option<u32>,
    /// Code page of the texts, which is often the one of the whole document.
    pub code_page: Option<u16>,
}

impl Properties {
    /// Read them from the top of a compound file; nothing in it is required.
    pub fn read<D: AsRef<[u8]>>(file: &CompoundFile<D>) -> Properties {
        let set = |name: &str| file.read(name).map(|bytes| PropertySet::parse(&bytes)).unwrap_or_default();
        let summary = set("\u{5}SummaryInformation");
        let document = set("\u{5}DocumentSummaryInformation");
        Properties {
            title: summary.text(2),
            subject: summary.text(3),
            author: summary.text(4),
            keywords: summary.text(5),
            comments: summary.text(6),
            last_author: summary.text(8),
            application: summary.text(18),
            company: document.text(15),
            category: document.text(2),
            created: summary.time(12),
            modified: summary.time(13),
            pages: summary.number(14).and_then(|n| u32::try_from(n).ok()).filter(|&n| n > 0),
            code_page: summary.code_page,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(i64),
    Real(f64),
    Bool(bool),
    Text(String),
    /// A Windows file time, or a length of time in the same 100 ns.
    Time(u64),
}

/// The first section of a property set stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PropertySet {
    pub code_page: Option<u16>,
    pub values: Vec<(u32, Value)>,
}

impl PropertySet {
    /// Read what can be read; a damaged property is left out.
    pub fn parse(data: &[u8]) -> PropertySet {
        Self::try_parse(data).unwrap_or_default()
    }

    fn try_parse(data: &[u8]) -> Option<PropertySet> {
        if u16_at(data, 0)? != 0xfffe {
            return None;
        }
        let section = data.get(u32_at(data, 44)? as usize..)?;
        let count = (u32_at(section, 4)? as usize).min(MAX_PROPERTIES);
        let places: Vec<(u32, usize)> = (0..count)
            .map_while(|i| Some((u32_at(section, 8 + i * 8)?, u32_at(section, 12 + i * 8)? as usize)))
            .collect();
        let code_page = places
            .iter()
            .find(|(id, _)| *id == 1)
            .and_then(|&(_, at)| u16_at(section, at.checked_add(4)?))
            .filter(|&page| page != 0);
        let values = places
            .iter()
            .filter(|(id, _)| *id > 1)
            .filter_map(|&(id, at)| Some((id, read_value(section.get(at..)?, code_page.unwrap_or(1252))?)))
            .collect();
        Some(PropertySet { code_page, values })
    }

    pub fn get(&self, id: u32) -> Option<&Value> {
        self.values.iter().find(|(key, _)| *key == id).map(|(_, value)| value)
    }

    /// A text, trimmed; none when it is empty.
    pub fn text(&self, id: u32) -> Option<String> {
        match self.get(id)? {
            Value::Text(text) => Some(text.trim()).filter(|t| !t.is_empty()).map(str::to_owned),
            _ => None,
        }
    }

    pub fn number(&self, id: u32) -> Option<i64> {
        match self.get(id)? {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn time(&self, id: u32) -> Option<u64> {
        match self.get(id)? {
            Value::Time(time) => Some(*time).filter(|&t| t != 0),
            _ => None,
        }
    }
}

fn read_value(data: &[u8], code_page: u16) -> Option<Value> {
    let value = data.get(4..)?;
    let word = || u32_at(value, 0);
    let long = || Some(word()? as u64 | (u32_at(value, 4)? as u64) << 32);
    Some(match u16_at(data, 0)? {
        2 => Value::Number(u16_at(value, 0)? as i16 as i64),
        18 => Value::Number(u16_at(value, 0)? as i64),
        3 | 22 => Value::Number(word()? as i32 as i64),
        19 | 23 => Value::Number(word()? as i64),
        20 => Value::Number(long()? as i64),
        5 => Value::Real(f64::from_bits(long()?)),
        11 => Value::Bool(u16_at(value, 0)? != 0),
        64 => Value::Time(long()?),
        30 => {
            let length = (word()? as usize).min(MAX_TEXT);
            let bytes = value.get(4..)?;
            Value::Text(until_zero(&text::decode_code_page(&bytes[..length.min(bytes.len())], code_page)))
        }
        31 => {
            let length = (word()? as usize).min(MAX_TEXT) * 2;
            let bytes = value.get(4..)?;
            Value::Text(until_zero(&text::decode_utf16_le(&bytes[..length.min(bytes.len())])))
        }
        _ => return None,
    })
}

fn until_zero(text: &str) -> String {
    text.split('\0').next().unwrap_or("").to_owned()
}
