//! The properties of a shape: numbers with a meaning each, some with data.

use super::Record;
use crate::data::Data;

/// Properties whose data is a list. Programs forget to count its first six
/// bytes now and then.
const LISTS: [u16; 10] = [0x145, 0x146, 0x151, 0x152, 0x155, 0x156, 0x157, 0x197, 0x1CF, 0x383];

/// The properties that count for a shape, the most special ones first.
#[derive(Clone, Debug, Default)]
pub struct Props<'a> {
    list: Vec<(u16, u32, Data<'a>)>,
}

impl<'a> Props<'a> {
    pub fn read(&mut self, record: &Record<'a>) {
        let data = record.data;
        let count = usize::from(record.instance).min(data.len() / 6);
        let mut rest = count * 6;
        for i in 0..count {
            let (id, value) = (data.u16(i * 6), data.u32(i * 6 + 2));
            let mut content = Data(&[]);
            if id & 0x8000 != 0 {
                let mut length = value as usize;
                if LISTS.contains(&(id & 0x3FFF)) && length > 0 {
                    let (items, size) = list_head(Data(data.part(rest, 6)));
                    if items * size == length {
                        length += 6;
                    }
                }
                content = Data(data.part(rest, length));
                rest = rest.saturating_add(length);
            }
            self.list.push((id & 0x3FFF, value, content));
        }
    }

    /// With those of another shape or the document, for what is not said here.
    pub fn over(&self, other: &Props<'a>) -> Props<'a> {
        Props { list: self.list.iter().chain(&other.list).copied().collect() }
    }

    pub fn get(&self, id: u16) -> Option<u32> {
        self.list.iter().find(|(found, ..)| *found == id).map(|(_, value, _)| *value)
    }

    pub fn int(&self, id: u16) -> Option<i32> {
        self.get(id).map(|value| value as i32)
    }

    /// A number with 16 bits behind the point.
    pub fn fixed(&self, id: u16) -> Option<f32> {
        self.int(id).map(|value| value as f32 / 65536.0)
    }

    /// Of the last property of a group of yes and no: each says in the upper
    /// half whether it is set at all.
    pub fn flag(&self, id: u16, bit: u32) -> Option<bool> {
        let said = self.list.iter().find(|(found, value, _)| *found == id && value >> 16 & bit != 0)?;
        Some(said.1 & bit != 0)
    }

    pub fn data(&self, id: u16) -> Option<Data<'a>> {
        self.list.iter().find(|(found, _, data)| *found == id && !data.is_empty()).map(|(.., data)| *data)
    }

    /// The items of a list.
    pub fn items(&self, id: u16) -> Vec<Data<'a>> {
        let Some(data) = self.data(id) else { return Vec::new() };
        let (count, size) = list_head(data);
        let count = count.min(data.len().saturating_sub(6) / size.max(1));
        (0..count).map(|i| Data(data.part(6 + i * size, size))).collect()
    }

    pub fn text(&self, id: u16) -> Option<String> {
        let data = self.data(id)?;
        let units: Vec<u16> = (0..data.len() / 2).map(|i| data.u16(i * 2)).take_while(|unit| *unit != 0).collect();
        Some(String::from_utf16_lossy(&units))
    }
}

/// How many items a list has, and how long each is.
fn list_head(data: Data) -> (usize, usize) {
    let size = match data.u16(4) {
        0xFFF0 => 4, // points of two small numbers
        size => usize::from(size),
    };
    (usize::from(data.u16(0)), size)
}
