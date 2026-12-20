//! The little JSON the viewer needs.

use std::fmt::{Display, Write};

/// Writes one value after the other, with commas where they belong.
#[derive(Default)]
pub struct Json {
    out: String,
    is_object: bool,
}

impl Json {
    /// An object, closed by [`Json::finish`].
    pub fn object() -> Self {
        Self { out: "{".into(), is_object: true }
    }

    pub fn finish(mut self) -> String {
        if self.is_object {
            self.out.push('}');
        }
        self.out
    }

    /// An object within this value.
    pub fn nested(&mut self, fields: impl FnOnce(&mut Self)) -> &mut Self {
        self.out.push('{');
        fields(self);
        self.out.push('}');
        self
    }

    pub fn key(&mut self, name: &str) -> &mut Self {
        if !self.out.ends_with('{') {
            self.out.push(',');
        }
        self.string(name);
        self.out.push(':');
        self
    }

    pub fn string(&mut self, value: &str) -> &mut Self {
        self.out.push('"');
        for c in value.chars() {
            match c {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                c if (c as u32) < 0x20 => self.write(format_args!("\\u{:04x}", c as u32)),
                c => self.out.push(c),
            }
        }
        self.out.push('"');
        self
    }

    /// A number, or `true` and `false`. JSON has no infinity and no NaN: 0 stands for them.
    pub fn value(&mut self, value: impl Display) -> &mut Self {
        let start = self.out.len();
        self.write(format_args!("{value}"));
        if self.out[start..].contains(['N', 'i']) {
            self.out.replace_range(start.., "0");
        }
        self
    }

    pub fn list<T>(&mut self, items: impl IntoIterator<Item = T>, mut each: impl FnMut(&mut Self, T)) -> &mut Self {
        self.out.push('[');
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            each(self, item);
        }
        self.out.push(']');
        self
    }

    fn write(&mut self, what: std::fmt::Arguments) {
        self.out.write_fmt(what).expect("writing to a string");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_objects_and_lists() {
        let mut json = Json::object();
        json.key("a\"b").string("c\\\n").key("n").value(f32::NAN).key("i").value(f64::INFINITY);
        json.key("l").list([1.5, -2.0], |json, v| {
            json.value(v);
        });
        json.key("o").nested(|json| {
            json.key("t").value(true);
        });
        assert_eq!(json.finish(), r#"{"a\"b":"c\\\u000a","n":0,"i":0,"l":[1.5,-2],"o":{"t":true}}"#);
    }
}
