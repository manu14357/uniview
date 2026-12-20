//! Writes the small descriptions that go to the page as JSON.

/// An object or list being written.
pub struct Json {
    out: String,
    /// A comma is due before the next entry.
    comma: bool,
}

impl Default for Json {
    fn default() -> Self {
        Json { out: String::new(), comma: false }
    }
}

impl Json {
    pub fn finish(self) -> String {
        self.out
    }

    fn entry(&mut self) {
        if self.comma {
            self.out.push(',');
        }
        self.comma = true;
    }

    /// The next value belongs to `name`.
    pub fn key(&mut self, name: &str) -> &mut Self {
        self.entry();
        self.string(name);
        self.out.push(':');
        self.comma = false;
        self
    }

    fn string(&mut self, text: &str) {
        self.out.push('"');
        for c in text.chars() {
            match c {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\n' => self.out.push_str("\\n"),
                '\0'..='\x1f' | '\u{2028}' | '\u{2029}' => self.out.push_str(&format!("\\u{:04x}", c as u32)),
                _ => self.out.push(c),
            }
        }
        self.out.push('"');
    }

    pub fn text(&mut self, text: &str) -> &mut Self {
        self.entry();
        self.string(text);
        self
    }

    pub fn number(&mut self, n: f64) -> &mut Self {
        self.entry();
        if n.is_finite() {
            // At most four digits after the point: these are sizes on the screen.
            self.out.push_str(&format!("{}", (n * 10_000.0).round() / 10_000.0));
        } else {
            self.out.push('0');
        }
        self
    }

    pub fn flag(&mut self, on: bool) -> &mut Self {
        self.raw(if on { "true" } else { "false" })
    }

    /// Something that is JSON already.
    pub fn raw(&mut self, json: &str) -> &mut Self {
        self.entry();
        self.out.push_str(json);
        self
    }

    fn within(&mut self, open: char, close: char, fill: impl FnOnce(&mut Self)) -> &mut Self {
        self.entry();
        self.out.push(open);
        self.comma = false;
        fill(self);
        self.out.push(close);
        self.comma = true;
        self
    }

    pub fn object(&mut self, fill: impl FnOnce(&mut Self)) -> &mut Self {
        self.within('{', '}', fill)
    }

    pub fn list(&mut self, fill: impl FnOnce(&mut Self)) -> &mut Self {
        self.within('[', ']', fill)
    }
}

/// One object as text.
pub fn object(fill: impl FnOnce(&mut Json)) -> String {
    let mut json = Json::default();
    json.object(fill);
    json.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_values() {
        let json = object(|j| {
            j.key("a").number(1.5).key("b").list(|j| {
                j.number(1.0).text("x\"\\\n\u{1}").flag(true).raw("null").list(|_| {});
            });
            j.key("c").object(|_| {}).key("d").number(f64::NAN);
        });
        assert_eq!(json, r#"{"a":1.5,"b":[1,"x\"\\\n\u0001",true,null,[]],"c":{},"d":0}"#);
    }
}
