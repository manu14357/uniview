//! The changes a file makes to a colour: lighter, more saturated, …

use uniview_opc::Node;

use super::parse_percent;
use crate::color::Color;

/// A colour between two changes; parts are 0 to 1, as on the screen (sRGB).
pub struct Mixer {
    rgb: [f64; 3],
    alpha: f64,
}

fn to_linear(value: f64) -> f64 {
    if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

impl Mixer {
    pub fn from_color(color: Color) -> Self {
        let part = |value: u8| f64::from(value) / 255.0;
        Self { rgb: [part(color.r), part(color.g), part(color.b)], alpha: part(color.a) }
    }

    pub fn from_linear(rgb: [f64; 3]) -> Self {
        Self { rgb: rgb.map(from_linear), alpha: 1.0 }
    }

    /// All three from 0 to 1.
    pub fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> Self {
        Self { rgb: hsl_to_rgb(hue, saturation, lightness), alpha: 1.0 }
    }

    /// Apply the children of a colour element, one after the other.
    pub fn change(mut self, node: Node) -> Color {
        for change in node.children() {
            let amount = change.attr("val").and_then(parse_percent).unwrap_or(1.0);
            self.apply(change.name(), amount, change.num("val").unwrap_or(0.0) / 21_600_000.0);
        }
        let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let [r, g, b] = self.rgb.map(byte);
        Color { r, g, b, a: byte(self.alpha) }
    }

    /// `turn` is the same value as `amount`, read as an angle: 1 is a full circle.
    fn apply(&mut self, name: &str, amount: f64, turn: f64) {
        match name {
            "alpha" => self.alpha = amount,
            "alphaMod" => self.alpha *= amount,
            "alphaOff" => self.alpha += amount,
            "tint" => self.linear(|value| value * amount + 1.0 - amount),
            "shade" => self.linear(|value| value * amount),
            "lum" => self.hsl(|hsl| hsl[2] = amount),
            "lumMod" => self.hsl(|hsl| hsl[2] *= amount),
            "lumOff" => self.hsl(|hsl| hsl[2] += amount),
            "sat" => self.hsl(|hsl| hsl[1] = amount),
            "satMod" => self.hsl(|hsl| hsl[1] *= amount),
            "satOff" => self.hsl(|hsl| hsl[1] += amount),
            "hue" => self.hsl(|hsl| hsl[0] = turn),
            "hueMod" => self.hsl(|hsl| hsl[0] *= amount),
            "hueOff" => self.hsl(|hsl| hsl[0] += turn),
            "comp" => self.hsl(|hsl| hsl[0] += 0.5),
            "inv" => self.linear(|value| 1.0 - value),
            "gray" => {
                let [r, g, b] = self.rgb;
                self.rgb = [0.299 * r + 0.587 * g + 0.114 * b; 3];
            }
            "gamma" => self.rgb = self.rgb.map(from_linear),
            "invGamma" => self.rgb = self.rgb.map(to_linear),
            _ => self.part(name, amount),
        }
        self.alpha = self.alpha.clamp(0.0, 1.0);
    }

    /// `red`, `greenMod`, `blueOff` and so on.
    fn part(&mut self, name: &str, amount: f64) {
        let parts = [("red", 0), ("green", 1), ("blue", 2)];
        let Some((change, i)) = parts.iter().find_map(|(part, i)| Some((name.strip_prefix(part)?, *i))) else { return };
        let value = to_linear(self.rgb[i]);
        self.rgb[i] = from_linear(match change {
            "" => amount,
            "Mod" => value * amount,
            "Off" => value + amount,
            _ => value,
        });
    }

    fn linear(&mut self, change: impl Fn(f64) -> f64) {
        self.rgb = self.rgb.map(|value| from_linear(change(to_linear(value))));
    }

    fn hsl(&mut self, change: impl FnOnce(&mut [f64; 3])) {
        let mut hsl = rgb_to_hsl(self.rgb);
        change(&mut hsl);
        self.rgb = hsl_to_rgb(hsl[0], hsl[1], hsl[2]);
    }
}

fn rgb_to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let (sum, range) = (high + low, high - low);
    if range < 1e-9 {
        return [0.0, 0.0, sum / 2.0];
    }
    let saturation = if sum <= 1.0 { range / sum } else { range / (2.0 - sum) };
    let sixth = match high {
        _ if high == r => (g - b) / range,
        _ if high == g => (b - r) / range + 2.0,
        _ => (r - g) / range + 4.0,
    };
    [(sixth / 6.0).rem_euclid(1.0), saturation, sum / 2.0]
}

fn hsl_to_rgb(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let (saturation, lightness) = (saturation.clamp(0.0, 1.0), lightness.clamp(0.0, 1.0));
    let hue = if hue.is_finite() { hue.rem_euclid(1.0) } else { 0.0 };
    let reach = saturation * lightness.min(1.0 - lightness);
    let part = |shift: f64| {
        let at = (shift + hue * 12.0) % 12.0;
        lightness - reach * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0)
    };
    [part(0.0), part(8.0), part(4.0)]
}
