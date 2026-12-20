//! Fields of forms: what was checked or chosen.

use uniview_drawing::data::Data;

pub enum Form {
    Checkbox(bool),
    Choice(String),
}

/// The state of a field, from its place in the data stream. Fields for text
/// have none: their text is in the document.
pub fn read(data: Data) -> Option<Form> {
    let head = usize::from(data.u16(4));
    let data = Data(data.part(head, (data.u32(0) as usize).saturating_sub(head)));
    let bits = data.u16(4);
    let kind = bits & 3;
    if data.u32(0) != 0xFFFF_FFFF || kind == 0 {
        return None;
    }
    let skip = |at: usize| at + 4 + 2 * usize::from(data.u16(at));
    // After the name comes what was chosen at first.
    let mut at = skip(10);
    let chosen = match bits >> 2 & 0x1F {
        25 => data.u16(at),
        own => own,
    };
    if kind == 1 {
        return Some(Form::Checkbox(chosen == 1));
    }
    at += 2;
    for _ in 0..5 {
        at = skip(at); // format, texts of help and macros
    }
    let count = data.u16(at + 2);
    at += 6;
    for _ in 0..chosen.min(count) {
        at += 2 + 2 * usize::from(data.u16(at));
    }
    let text = data.part(at + 2, 2 * usize::from(data.u16(at)));
    Some(Form::Choice(uniview_cfb::text::decode_utf16_le(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen() {
        let text = |text: &str| -> Vec<u8> {
            let units: Vec<u8> = text.encode_utf16().flat_map(|unit| unit.to_le_bytes()).collect();
            [&(units.len() as u16 / 2).to_le_bytes()[..], &units].concat()
        };
        let zero = |name: &str| [text(name), vec![0, 0]].concat();
        let field = |bits: u16, rest: &[u8]| {
            let content = [&[0xFF; 4][..], &bits.to_le_bytes(), &[0; 4], &zero("Name"), rest].concat();
            let head = [&(content.len() as u32 + 8).to_le_bytes()[..], &8u16.to_le_bytes(), &[0, 0], &content].concat();
            read(Data(&head))
        };
        assert!(matches!(field(1 | 1 << 2, &[0, 0]), Some(Form::Checkbox(true))));
        assert!(matches!(field(1 | 25 << 2, &[1, 0]), Some(Form::Checkbox(true))));
        assert!(matches!(field(1, &[1, 0]), Some(Form::Checkbox(false))));
        let choices = [&[0xFF, 0xFF, 2, 0, 0, 0][..], &text("one"), &text("two")].concat();
        let rest = [vec![0, 0], zero(""), zero("h"), zero("s"), zero(""), zero(""), choices].concat();
        assert!(matches!(field(2 | 1 << 2, &rest), Some(Form::Choice(text)) if text == "two"));
        assert!(field(0, &[]).is_none());
        assert!(read(Data(&[])).is_none());
    }
}
