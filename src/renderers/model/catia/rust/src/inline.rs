//! The components of an assembly in the form that releases up to V5 R16
//! write: each object has its texts and attributes in itself, and not in lists.

use uniview_model::{Placement, IDENTITY};

use crate::bytes::{find_all, to_text, Reader};
use crate::graph::whole_number;

const START: &[u8] = b"OSMB";
/// From there to the two texts about the release, which are texts like any other.
const TO_TEXTS: usize = 6;

const OBJECT: u8 = 0x00;
const END: u8 = 0xfe;
const IDENTITY_MARK: u8 = 0xea;

#[derive(Default)]
pub struct Objects {
    pub name: String,
    pub components: Vec<Component>,
}

pub struct Component {
    pub name: String,
    /// What it is a use of.
    pub product: String,
    pub placement: Placement,
}

/// What is used of an object.
struct Object<'a> {
    name: &'a [u8],
    instance_name: Option<&'a [u8]>,
    is_product: bool,
    position: Option<Placement>,
}

pub fn read(data: &[u8]) -> Option<Objects> {
    let start = find_all(data, START).next()? + TO_TEXTS;
    let mut parser = Parser { reader: Reader::new(data, start), texts: Vec::new() };
    parser.text()?;
    parser.text()?;
    let END = parser.reader.byte()? else { return None };
    parser.number()?;

    let mut objects = Objects::default();
    // A component is placed by the object that comes right after it.
    let mut is_placed = true;
    while let Some(object) = parser.object() {
        if let Some(name) = object.instance_name {
            objects.components.push(Component { name: to_text(name), product: to_text(object.name), placement: IDENTITY });
            is_placed = false;
            continue;
        }
        if let (false, Some(last), Some(position)) = (is_placed, objects.components.last_mut(), object.position) {
            last.placement = position;
        }
        is_placed = true;
        if object.is_product && objects.name.is_empty() {
            objects.name = to_text(object.name);
        }
    }
    Some(objects)
}

struct Parser<'a> {
    reader: Reader<'a>,
    /// Texts that occurred; later ones refer to them.
    texts: Vec<&'a [u8]>,
}

enum Value<'a> {
    Text(&'a [u8]),
    Number(f64),
    Other,
}

impl<'a> Parser<'a> {
    fn object(&mut self) -> Option<Object<'a>> {
        let OBJECT = self.reader.byte()? else { return None };
        let mut object = Object { name: self.text()?, instance_name: None, is_product: false, position: None };
        while matches!(self.reader.peek()?, 0x80..=0xe4) {
            self.number()?;
        }
        if self.reader.byte()? == END {
            let _mark_and_document = self.reader.take(17)?;
        }
        let _kind = self.reader.take(2)?;
        if self.reader.peek()? != IDENTITY_MARK {
            self.number()?;
        }
        let IDENTITY_MARK = self.reader.byte()? else { return None };
        let _identity = self.reader.take(4)?;
        for _ in 1..self.number()? {
            self.text()?;
        }
        if matches!(self.reader.peek()?, 0xe5 | 0xfd) {
            self.value()?;
        }
        self.number()?;

        while !matches!(self.reader.peek()?, END | OBJECT) {
            let attribute = self.text()?;
            self.number()?;
            let is_longer = self.reader.byte()? == 0xe9;
            let _type = self.reader.take(if is_longer { 3 } else { 2 })?;
            let values = self.values()?;
            match attribute {
                b"_InstanceName" => object.instance_name = values.iter().rev().find_map(|value| match value {
                        Value::Text(text) if !text.is_empty() => Some(*text),
                        _ => None,
                    }),
                b"_PartNumber" => object.is_product = true,
                b"_Position" => object.position = to_placement(&values),
                _ => {}
            }
        }
        if self.reader.peek() == Some(END) {
            self.reader.at += 1;
        }
        Some(object)
    }

    /// Everything up to the end of an attribute.
    fn values(&mut self) -> Option<Vec<Value<'a>>> {
        self.text()?;
        if self.reader.peek()? == END {
            // The attribute refers to nothing.
            self.reader.at += 1;
        }
        let mut values = Vec::new();
        while self.reader.peek()? != END {
            values.push(self.value()?);
        }
        self.reader.at += 1;
        Some(values)
    }

    fn value(&mut self) -> Option<Value<'a>> {
        let kind = self.reader.peek()?;
        Some(match kind {
            0..=0x7f => Value::Text(self.text()?),
            0x80..=0xe4 => self.number().map(|_| Value::Other)?,
            _ => {
                self.reader.at += 1;
                match kind {
                    0xe5 => {
                        let length = self.reader.u32()? as usize;
                        self.reader.take(length)?;
                        Value::Other
                    }
                    0xe6 => Value::Number(self.reader.f64()?),
                    0xe7 => Value::Number(1.0),
                    0xe8 => Value::Number(0.0),
                    0xe9 => Value::Number(-1.0),
                    _ => Value::Other,
                }
            }
        })
    }

    /// A new text with its length, which counts itself, or the place of one
    /// that occurred before.
    fn text(&mut self) -> Option<&'a [u8]> {
        const FIRST: u8 = 0x34;
        let kind = self.reader.byte()?;
        let length = match kind {
            0 => self.reader.u32()? as usize,
            1..=0x31 => usize::from(kind) - 1,
            0x32 | FIRST..=0x7f => {
                let place = if kind == 0x32 { self.reader.u32()? as usize } else { usize::from(kind - FIRST) };
                return Some(self.texts.get(place).copied().unwrap_or_default());
            }
            _ => return None,
        };
        let text = self.reader.take(length)?;
        if kind != 1 {
            self.texts.push(text);
        }
        Some(text)
    }

    fn number(&mut self) -> Option<u32> {
        whole_number(&mut self.reader)
    }
}

/// Where the three axes point to, and then the origin.
fn to_placement(values: &[Value]) -> Option<Placement> {
    let number = |value: &Value| match value {
        Value::Number(number) if number.is_finite() => Some(*number),
        _ => None,
    };
    let numbers: Vec<f64> = values.last_chunk::<12>()?.iter().map(number).collect::<Option<_>>()?;
    Some([0, 1, 2].map(|row| [0, 3, 6, 9].map(|column| numbers[row + column])))
}
