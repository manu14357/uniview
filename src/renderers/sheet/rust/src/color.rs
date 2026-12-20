//! Colours of a workbook: the 56 colours of old Excel, theme colours and tints.

pub use crate::numfmt::Rgb;

/// The colours that `[Color1]` to `[Color56]` and the index numbers 8 to 63 stand for.
pub const PALETTE: [Rgb; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, //
    0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, //
    0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, //
    0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, //
    0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, //
    0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696, //
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];

/// The twelve theme colours in the order in which cells number them: light 1,
/// dark 1, light 2, dark 2, six accents, link, followed link.
pub type Theme = [Rgb; 12];

/// Office 2007 to 2019; used when a file names a theme colour but has no theme.
pub const OFFICE_THEME: Theme = [
    0xFFFFFF, 0x000000, 0xEEECE1, 0x1F497D, 0x4F81BD, 0xC0504D, 0x9BBB59, 0x8064A2, 0x4BACC6, 0xF79646, 0x0000FF, 0x800080,
];

/// A colour as a file gives it. `Auto` is the colour of the window: black text
/// on white on paper, and whatever suits the theme on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Color {
    #[default]
    Auto,
    Rgb(Rgb),
    /// The text colour of the theme without a tint, which nearly every cell has.
    Text(Rgb),
}

impl Color {
    pub fn rgb(self) -> Option<Rgb> {
        match self {
            Color::Auto => None,
            Color::Rgb(c) | Color::Text(c) => Some(c),
        }
    }

    /// As JSON for the page: `null` follows the theme of the viewer.
    pub fn json(self) -> String {
        match self {
            Color::Rgb(c) => hex(c),
            Color::Text(c) if c != 0 => hex(c),
            _ => "null".to_string(),
        }
    }
}

pub fn hex(c: Rgb) -> String {
    format!("\"#{:06x}\"", c & 0xFFFFFF)
}

/// The colours a workbook defines for itself.
#[derive(Clone, Debug)]
pub struct Colors {
    pub theme: Theme,
    pub palette: [Rgb; 56],
}

impl Default for Colors {
    fn default() -> Self {
        Colors { theme: OFFICE_THEME, palette: PALETTE }
    }
}

impl Colors {
    pub fn indexed(&self, index: u32) -> Color {
        match index {
            0..=7 => Color::Rgb(PALETTE[index as usize]),
            8..=63 => Color::Rgb(self.palette[index as usize - 8]),
            _ => Color::Auto,
        }
    }

    pub fn themed(&self, index: u32, tint: f64) -> Color {
        let Some(&rgb) = self.theme.get(index as usize) else { return Color::Auto };
        if index == 1 && tint == 0.0 {
            Color::Text(rgb)
        } else {
            Color::Rgb(tinted(rgb, tint))
        }
    }
}

/// Lighter for a positive tint, darker for a negative one, up to 1.
pub fn tinted(rgb: Rgb, tint: f64) -> Rgb {
    if tint == 0.0 || !tint.is_finite() {
        return rgb;
    }
    let (h, l, s) = hls(rgb);
    let tint = tint.clamp(-1.0, 1.0);
    from_hls(h, if tint < 0.0 { l * (1.0 + tint) } else { l * (1.0 - tint) + tint }, s)
}

pub fn parts(rgb: Rgb) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from(rgb >> shift & 0xFF))
}

pub fn from_parts(parts: [f64; 3]) -> Rgb {
    parts.iter().fold(0, |rgb, p| rgb << 8 | p.round().clamp(0.0, 255.0) as Rgb)
}

/// The colour `t` of the way from `a` to `b`.
pub fn between(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let (a, b) = (parts(a), parts(b));
    from_parts([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t))
}

/// Hue, lightness and saturation, each from 0 to 1.
pub fn hls(rgb: Rgb) -> (f64, f64, f64) {
    let [r, g, b] = parts(rgb).map(|p| p / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, l, 0.0);
    }
    let s = if l <= 0.5 { d / (max + min) } else { d / (2.0 - max - min) };
    let h = if max == r {
        (g - b) / d
    } else if max == g {
        2.0 + (b - r) / d
    } else {
        4.0 + (r - g) / d
    };
    ((h / 6.0).rem_euclid(1.0), l, s)
}

pub fn from_hls(h: f64, l: f64, s: f64) -> Rgb {
    let top = if l <= 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let low = 2.0 * l - top;
    let part = |h: f64| {
        let h = h.rem_euclid(1.0);
        255.0
            * if h < 1.0 / 6.0 {
                low + (top - low) * h * 6.0
            } else if h < 0.5 {
                top
            } else if h < 2.0 / 3.0 {
                low + (top - low) * (2.0 / 3.0 - h) * 6.0
            } else {
                low
            }
    };
    from_parts([part(h + 1.0 / 3.0), part(h), part(h - 1.0 / 3.0)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tints_as_excel_does() {
        // Accent 1 of Office 2007, "Lighter 80 %" and "Darker 25 %".
        let close = |a: Rgb, b: Rgb| parts(a).iter().zip(parts(b)).all(|(a, b)| (a - b).abs() <= 1.0);
        assert!(close(tinted(0x4F81BD, 0.799_981_688_894_314_4), 0xDCE6F1));
        assert!(close(tinted(0x4F81BD, -0.249_977_111_117_893), 0x366092));
        assert_eq!(tinted(0xFFFFFF, -0.5), 0x808080);
        assert_eq!(tinted(0x123456, 0.0), 0x123456);
        assert_eq!(tinted(0x000000, 1.0), 0xFFFFFF);
    }

    #[test]
    fn unknown_colours_are_automatic() {
        let colors = Colors::default();
        assert_eq!(colors.indexed(64), Color::Auto);
        assert_eq!(colors.indexed(10), Color::Rgb(0xFF0000));
        assert_eq!(colors.themed(99, 0.0), Color::Auto);
        assert_eq!(colors.themed(1, 0.0), Color::Text(0));
    }
}
