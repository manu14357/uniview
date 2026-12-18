//! The colours of a part, from the face styles in `Display/Styles`.

use crate::bytes::{find, u32_at};
use crate::container::Container;
use crate::shape::unpack;

/// The number of "Model Default", the grey of parts that have no style.
const MODEL_DEFAULT: u32 = 0x8000_0027;

pub struct Styles {
    library: Vec<u8>,
    /// The style of bodies without one.
    part: u32,
    /// The style of threaded faces. Solid Edge draws a picture of a thread in
    /// its place, so its colour is never seen.
    thread: u32,
}

impl Styles {
    /// The styles of the part whose streams are in `folder`.
    pub fn read(container: &Container, folder: &str) -> Self {
        let defaults = container.stream(&format!("{folder}Display/Styles/DefaultStyles")).unwrap_or_default();
        let list = container.stream(&format!("{folder}PartsLiteData")).unwrap_or_default();
        let library = container.stream(&format!("{folder}Display/Styles/Library0")).and_then(|stream| unpack(&stream));
        Self {
            library: library.unwrap_or_default(),
            part: u32_at(&defaults, 4).unwrap_or(0),
            thread: u32_at(&list, 28).unwrap_or(0),
        }
    }

    /// The colours of the faces of a body, by the styles of each.
    pub fn colors(&self, faces: impl Iterator<Item = [u32; 2]> + Clone) -> Vec<Option<[u8; 4]>> {
        let is_seen = |style: &u32| *style != 0 && *style != self.thread;
        let body = faces.clone().map(|[body, _]| body).find(is_seen).unwrap_or(self.part);
        let mut known: Vec<(u32, Option<[u8; 4]>)> = Vec::new();
        faces
            .map(|[of_body, own]| {
                let style = [own, of_body].into_iter().find(is_seen);
                let style = style.unwrap_or(if of_body == self.thread { body } else { self.part });
                if let Some((_, color)) = known.iter().find(|(known, _)| *known == style) {
                    return *color;
                }
                let color = self.color(style);
                known.push((style, color));
                color
            })
            .collect()
    }

    /// `None` for the default, which follows the viewer's theme.
    fn color(&self, style: u32) -> Option<[u8; 4]> {
        /// How often the number of a style may turn up elsewhere.
        const MOST_TRIES: usize = 1000;
        /// From the end of the name: what the colour is under full light, and
        /// how much of what is behind can be seen.
        const DIFFUSE: usize = 32;
        const TRANSPARENCY: usize = 100;
        if style == 0 || style == MODEL_DEFAULT {
            return None;
        }
        let number = style.to_le_bytes();
        let mut from = 0;
        for _ in 0..MOST_TRIES {
            let at = find(&self.library, &number, from)?;
            from = at + 1;
            // The start of a record: its version, a 5, a kind and the number.
            let Some(start) = at.checked_sub(12) else { continue };
            let is_style = matches!(u32_at(&self.library, start), Some(0x0202_0007 | 0x0201_0007));
            if !is_style || u32_at(&self.library, start + 4) != Some(5) {
                continue;
            }
            let end = at + 8 + 2 * u32_at(&self.library, at + 4)? as usize;
            let value = |at: usize| u32_at(&self.library, end + at).map(f32::from_bits);
            let byte = |share: f32| (share.clamp(0.0, 1.0) * 255.0).round() as u8;
            let [r, g, b] = [0, 4, 8].map(|i| value(DIFFUSE + i).map(byte));
            return Some([r?, g?, b?, byte(1.0 - value(TRANSPARENCY)?).max(1)]);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(number: u32, name: &str, color: [f32; 3], transparency: f32) -> Vec<u8> {
        let mut bytes = Vec::new();
        for word in [0x0202_0007, 5, 5, number, name.len() as u32] {
            bytes.extend(u32::to_le_bytes(word));
        }
        bytes.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        let mut values = [0.0; 28];
        values[8..11].copy_from_slice(&color);
        values[25] = transparency;
        bytes.extend(values.iter().flat_map(|v: &f32| v.to_le_bytes()));
        bytes
    }

    #[test]
    fn the_style_of_the_face_comes_first() {
        let [red, glass, thread] = [0x8000_002c_u32, 0x8000_0030, 0x8000_0032];
        let mut library = red.to_le_bytes().to_vec();
        library.extend(style(red, "Red", [0.8, 0.0, 0.0], 0.0));
        library.extend(style(glass, "Glass", [1.0, 1.0, 0.4], 0.6));
        let styles = Styles { library, part: MODEL_DEFAULT, thread };
        let color = |faces: &[[u32; 2]]| styles.colors(faces.iter().copied());
        let (r, g) = (Some([204, 0, 0, 255]), Some([255, 255, 102, 102]));
        assert_eq!(color(&[[red, 0], [0, 0], [red, glass], [0, glass], [thread, 0]]), [r, None, g, g, r]);
        assert_eq!(color(&[[thread, 0], [0x8000_0099, 0]]), [None, None]);
    }
}
