//! The components of an assembly that keeps neither a mesh nor a list of them
//! as text. Programs of part catalogues save such files, in the format of about
//! 2004. What is needed is in the stream of the configuration: a series of
//! objects, some of them with the number of another one.

use uniview_model::Placement;

use crate::bytes::{find, Reader};
use crate::tree::{Component, Tree};

const METRE: f64 = 1000.0;
/// Before the number of an object. With this bit it is that of a class.
const NUMBER: u16 = 0x7fff;
const IS_CLASS: u32 = 1 << 31;
/// Before the name of a class that was not there before.
const NEW_CLASS: u16 = 0xffff;
const MOST_COMPONENTS: u32 = 200_000;

/// `None` when this is something else, or not all of it is understood: an
/// assembly without some of its parts would look like a whole one.
pub fn read(data: &[u8]) -> Option<Tree> {
    let mut reader = Reader::new(data, 0);
    class(&mut reader, "moAssembly_c")?;
    let mut files = Files::read(&mut reader)?;
    reader.at = find(data, b"moUnitComponent_c", reader.at, data.len())?;
    reader.at = find(data, b"moReference_c", reader.at, data.len())? + b"moReference_c".len();
    let mut components = Vec::new();
    loop {
        number(&mut reader)?;
        components.push(component(&mut reader, &files)?);
        // The next one is of the class of the first, which has a number now.
        reader.skip(28)?;
        match reader.clone().u16()? {
            NUMBER => number(&mut reader)?,
            _ => break,
        };
    }
    class(&mut reader, "moMateGroup_c")?;
    let own = files.list.pop()?;
    (components.len() == files.list.len()).then_some(Tree { name: own.name, components, suppressed: Vec::new() })
}

fn component(reader: &mut Reader, files: &Files) -> Option<Component> {
    let name = reader.text()?;
    reader.skip(105)?;
    let placement = placement(reader)?;
    reader.skip(2)?;
    let file = files.get(number(reader)?)?.path.clone();
    reader.skip(8)?;
    let configuration = reader.text()?;
    Some(Component { parent: None, path: name.clone(), name, file, configuration, placement, is_visible: true, is_group: false })
}

/// The images of the axes, the place in metres, and the scale.
fn placement(reader: &mut Reader) -> Option<Placement> {
    let mut values = [0.0; 13];
    for (value, bytes) in values.iter_mut().zip(reader.take(13 * 8)?.as_chunks().0) {
        *value = f64::from_le_bytes(*bytes);
    }
    let is_turn = values[..9].iter().all(|value| value.abs() < 1.001) && values[12] == 1.0;
    let is_place = values[9..12].iter().all(|value| value.is_finite());
    let row = |i: usize| [values[i], values[3 + i], values[6 + i], values[9 + i] * METRE];
    (is_turn && is_place).then(|| [row(0), row(1), row(2)])
}

struct File {
    name: String,
    path: String,
}

/// One for every component, and then the assembly itself.
struct Files {
    list: Vec<File>,
    /// The number of the class of texts, from which those of the files follow.
    texts: u32,
}

impl Files {
    fn read(reader: &mut Reader) -> Option<Self> {
        const LIST: &[u8] = b"moExtObjectList_c";
        reader.at = find(reader.data, LIST, reader.at, reader.data.len())? + LIST.len();
        reader.skip(2)?;
        let count = reader.u32().filter(|count| (1..MOST_COMPONENTS).contains(count))?;
        for name in ["moExtObject_c", "moObjFileDef_c", "moCStringHandle_c"] {
            class(reader, name)?;
        }
        let (first, texts) = file(reader)?;
        // A file, the entry for it and a text in that, each with its class.
        let next: Vec<u8> = [texts.checked_sub(4)?, texts - 2, texts].iter().flat_map(|class| reference(class | IS_CLASS)).collect();
        let mut list = vec![first];
        for _ in 0..count {
            reader.at = find(reader.data, &next, reader.at, reader.at.saturating_add(1000))? + next.len();
            list.push(file(reader)?.0);
        }
        Some(Self { list, texts })
    }

    /// The objects of a file have four numbers. Between those of the first one
    /// are the classes.
    fn get(&self, number: u32) -> Option<&File> {
        let index = match number.checked_sub(self.texts) {
            None => (number + 3 == self.texts).then_some(0)?,
            Some(after) => (after % 4 == 3).then_some(after as usize / 4 + 1)?,
        };
        // The last one is the assembly.
        self.list[..self.list.len() - 1].get(index)
    }
}

/// The name and the path of a file, and the number of the class of texts.
fn file(reader: &mut Reader) -> Option<(File, u32)> {
    let name = reader.text()?;
    reader.skip(4)?;
    let texts = number(reader)?.checked_sub(IS_CLASS)?;
    Some((File { name, path: reader.text()? }, texts))
}

fn reference(number: u32) -> [u8; 6] {
    let ([a, b], [c, d, e, f]) = (NUMBER.to_le_bytes(), number.to_le_bytes());
    [a, b, c, d, e, f]
}

fn number(reader: &mut Reader) -> Option<u32> {
    (reader.u16()? == NUMBER).then_some(())?;
    reader.u32()
}

fn class(reader: &mut Reader, name: &str) -> Option<()> {
    (reader.u16()? == NEW_CLASS).then_some(())?;
    reader.skip(2)?;
    let length = reader.u16()?;
    (reader.take(length.into())? == name.as_bytes()).then_some(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing::Bytes;

    const TURNED: [f64; 9] = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    const TEXTS: u32 = 0x34;

    impl Bytes {
        fn number(self, number: u32) -> Self {
            self.raw(&reference(number))
        }

        fn file(self, name: &str) -> Self {
            let path = format!("C:\\catalogue\\{name}");
            self.text(name.split('.').next().unwrap()).zeros(4).number(TEXTS | IS_CLASS).text(&path).zeros(4 + 26)
        }

        fn next_file(self, name: &str) -> Self {
            self.number((TEXTS - 4) | IS_CLASS).number((TEXTS - 2) | IS_CLASS).number(TEXTS | IS_CLASS).file(name)
        }

        fn component(self, name: &str, turn: [f64; 9], place: [f64; 3], file: u32) -> Self {
            let placed = self.number(0x3f | IS_CLASS).text(name).zeros(105).f64s(&turn).f64s(&place).f64s(&[1.0]);
            placed.zeros(2).number(file).zeros(8).text("Default").zeros(28)
        }
    }

    /// An assembly of a pin that is there twice and a plate.
    pub fn assembly(files: [u32; 3]) -> Vec<u8> {
        let list = Bytes::default().class("moAssembly_c").zeros(50).class("moExtObjectList_c").raw(&[0xff; 2]).u32s(&[3]);
        let list = list.class("moExtObject_c").class("moObjFileDef_c").class("moCStringHandle_c").file("pin.sldprt");
        let list = list.next_file("pin.sldprt").next_file("plate.sldprt").next_file("clamp.sldasm").zeros(90);
        let start = list.class("moUnitComponent_c").zeros(90).class("moReference_c");
        let first = start.component("pin-1", TURNED, [0.001, 0.002, 0.003], files[0]).number(0x6c | IS_CLASS);
        let second = first.component("pin-1", TURNED, [0.0; 3], files[1]).number(0x6c | IS_CLASS);
        second.component("plate-1", TURNED, [0.0; 3], files[2]).class("moMateGroup_c").zeros(40).0
    }

    pub const FILES: [u32; 3] = [TEXTS - 3, TEXTS + 3, TEXTS + 7];

    #[test]
    fn reads_the_parts_with_their_files_and_places() {
        let tree = read(&assembly(FILES)).unwrap();
        assert_eq!(tree.name, "clamp");
        let [pin, _, plate] = &tree.components[..] else { panic!() };
        assert_eq!((&*pin.name, &*pin.file, &*pin.configuration), ("pin-1", "C:\\catalogue\\pin.sldprt", "Default"));
        assert_eq!(pin.placement, [[0.0, -1.0, 0.0, 1.0], [1.0, 0.0, 0.0, 2.0], [0.0, 0.0, 1.0, 3.0]]);
        assert_eq!((&*plate.name, &*plate.file), ("plate-1", "C:\\catalogue\\plate.sldprt"));
        // The files can be used in another order.
        let turned = read(&assembly([FILES[2], FILES[0], FILES[1]])).unwrap();
        assert_eq!(turned.components[0].file, "C:\\catalogue\\plate.sldprt");
    }

    #[test]
    fn reads_nothing_when_a_part_is_not_understood() {
        for wrong in [0, TEXTS - 2, TEXTS, TEXTS + 4, TEXTS + 11, u32::MAX] {
            assert!(read(&assembly([FILES[0], FILES[1], wrong])).is_none(), "{wrong}");
        }
        let whole = assembly(FILES);
        let end = whole.len() - 40;
        assert!((0..end).all(|end| read(&whole[..end]).is_none()) && read(&whole[..end]).is_some());
        // Whatever is damaged, it ends without a panic.
        for at in 0..whole.len() {
            for value in [0, 0x7f, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                read(&damaged);
            }
        }
    }
}
