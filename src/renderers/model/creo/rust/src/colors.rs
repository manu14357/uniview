//! The colours of a part and of single faces.

use std::collections::HashMap;

use uniview_model::DEFAULT_COLOR;

use crate::container::{find, Container};
use crate::values::{Values, NONE};

#[derive(Default)]
pub struct Colors {
    part: Option<[u8; 4]>,
    faces: HashMap<u32, [u8; 4]>,
}

impl Colors {
    pub fn read(file: &Container) -> Self {
        file.section("NeuPrtSld").and_then(|data| read(&data)).unwrap_or_default()
    }

    pub fn of(&self, face: u32) -> [u8; 4] {
        self.faces.get(&face).copied().or(self.part).unwrap_or(DEFAULT_COLOR)
    }

    /// The colour of a part whose faces are not known: its own, or the one that
    /// all coloured faces share.
    pub fn of_part(&self) -> [u8; 4] {
        let mut colors = self.faces.values();
        let shared = colors.next().filter(|first| colors.all(|color| color == *first));
        self.part.or(shared.copied()).unwrap_or(DEFAULT_COLOR)
    }
}

fn read(data: &[u8]) -> Option<Colors> {
    const TABLE: &[u8] = b"\xe0\0color_tab\0";
    const USES: &[u8] = b"\xe0\0element_colors\0";
    let start = find(data, TABLE)? + TABLE.len();
    let end = start + find(&data[start..], USES)?;
    let table = table(&data[..end], start);

    let mut values = Values::new(data, end + USES.len());
    let count = values.count(0)?;
    // Rows may hold a lot about pictures, but all begin with the same mark.
    let mark = [b"\xf3", data.get(values.at..)?.get(..find(data.get(values.at..)?, b"\xfb")?)?, b"\xe2"].concat();
    let mut colors = Colors::default();
    for _ in 0..count {
        values.skip()?;
        if values.peek() == Some(0xe2) {
            values.at += 1;
        }
        let Some((element, [outside, inside])) = values.next_int().zip(values.pair()) else { break };
        let color = table.get(if outside == NONE { inside } else { outside } as usize).copied();
        if element == NONE {
            colors.part = color;
        } else if let Some(color) = color {
            colors.faces.insert(element, color);
        }
        let Some(next) = data.get(values.at..).and_then(|rest| find(rest, &mark)) else { break };
        values.at += next + mark.len() - 1;
    }
    Some(colors)
}

fn table(data: &[u8], start: usize) -> Vec<[u8; 4]> {
    let mut values = Values::new(data, start);
    let count = values.count(0).unwrap_or(0);
    let mut table = Vec::new();
    while table.len() < count {
        // After the numbers of a row may come the names of pictures.
        let Some(next) = data.get(values.at..).and_then(|rest| rest.iter().position(|b| *b == 0xe2)) else { break };
        values.at += next + 1;
        let mut row = values.clone();
        if let Some(color) = color(&mut row) {
            table.push(color);
            values = row;
        }
    }
    table
}

fn color(values: &mut Values) -> Option<[u8; 4]> {
    let [r, g, b] = values.list()?;
    let mut light = [0.0; 5];
    for share in &mut light {
        [*share] = values.list()?;
    }
    values.list::<3>()?; // highlight
    values.list::<1>()?; // reflection
    let [.., clearness] = light;
    let is_share = |share: &f64| (0.0..=1.0).contains(share);
    let byte = |share: f64| (share * 255.0).round() as u8;
    [r, g, b, clearness].iter().all(is_share).then(|| [byte(r), byte(g), byte(b), byte(1.0 - clearness)])
}
