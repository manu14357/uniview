//! Colours as they end up on the canvas.

/// Red, green, blue and opacity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const CLEAR: Self = Self { r: 0, g: 0, b: 0, a: 0 };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// From a number like `0x4472C4`.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// From `4472C4`; also with `#` in front, or with an alpha byte in front
    /// (`FF4472C4`), which is read as opacity.
    pub fn parse_hex(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Self::hex(value)),
            8 => Some(Self { a: (value >> 24) as u8, ..Self::hex(value) }),
            _ => None,
        }
    }

    /// As opaque as before times `opacity` (0 to 1).
    pub fn faded(self, opacity: f32) -> Self {
        Self { a: (f32::from(self.a) * opacity.clamp(0.0, 1.0)).round() as u8, ..self }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Self { r: mix(self.r, other.r), g: mix(self.g, other.g), b: mix(self.b, other.b), a: mix(self.a, other.a) }
    }

    /// How bright it looks, 0 to 1, to choose a readable colour over it.
    pub fn luminance(self) -> f32 {
        (0.299 * f32::from(self.r) + 0.587 * f32::from(self.g) + 0.114 * f32::from(self.b)) / 255.0
    }

    /// `0xRRGGBBAA`, as the display list stores it.
    pub fn bits(self) -> u32 {
        u32::from_be_bytes([self.r, self.g, self.b, self.a])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hexadecimal_colours() {
        assert_eq!(Color::parse_hex("4472C4"), Some(Color::rgb(0x44, 0x72, 0xC4)));
        assert_eq!(Color::parse_hex("#804472c4"), Some(Color { r: 0x44, g: 0x72, b: 0xC4, a: 0x80 }));
        for bad in ["", "red", "12345", "é12345", "-12345", "+12345"] {
            assert_eq!(Color::parse_hex(bad), None, "{bad}");
        }
        assert_eq!(Color::hex(0x010203).faded(0.5).bits(), 0x0102_0380);
        assert_eq!(Color::BLACK.mix(Color::WHITE, 0.5), Color::rgb(128, 128, 128));
    }
}
