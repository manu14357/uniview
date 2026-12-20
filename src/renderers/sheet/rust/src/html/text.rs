//! The text of a cell as a browser would show it: white space counts once,
//! and elements such as `<b>` change the font of a part.

use crate::grid::{Run, NO_XF};
use crate::style::{place, Font, Styles};

use super::css::Look;

#[derive(Default)]
pub struct Writer {
    text: String,
    runs: Vec<Run>,
    /// The elements that are open, with the font inside of them.
    open: Vec<(String, Font, u32)>,
    /// White space was read that is only written when more text follows.
    space: bool,
    lines: usize,
}

impl Writer {
    pub fn push(&mut self, text: &str) {
        for c in text.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                self.space = true;
                continue;
            }
            if !self.text.is_empty() {
                self.text.extend(std::iter::repeat_n('\n', self.lines));
                if self.space && self.lines == 0 {
                    self.text.push(' ');
                }
            }
            (self.space, self.lines) = (false, 0);
            let font = self.open.last().map_or(NO_XF, |(_, _, font)| *font);
            if self.runs.last().map_or(NO_XF, |run| run.font) != font {
                self.runs.push(Run { start: self.text.len() as u32, font });
            }
            // Spaces that do not break are only there to keep a cell open.
            self.text.push(if c == '\u{a0}' { ' ' } else { c });
        }
    }

    /// Breaks in a row count once, as paragraphs in each other cause them.
    pub fn line_break(&mut self) {
        self.lines = 1;
    }

    pub fn open(&mut self, name: &str, declarations: &str, cell: &Font, styles: &mut Styles) {
        // Elements that are never closed must not pile up.
        if self.open.len() >= 64 {
            return;
        }
        let mut look = Look { font: self.open.last().map_or(cell, |(_, font, _)| font).clone(), ..Look::default() };
        look.apply(declarations);
        let number = match &look.font == cell {
            true => NO_XF,
            false => place(&mut styles.fonts, look.font.clone()),
        };
        self.open.push((name.to_string(), look.font, number));
    }

    pub fn close(&mut self, name: &str) {
        if let Some(at) = self.open.iter().rposition(|(open, ..)| open == name) {
            self.open.truncate(at);
        }
    }

    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// The text without white space around it, and its runs.
    pub fn finish(&mut self) -> (String, Vec<Run>) {
        let text = std::mem::take(&mut self.text);
        let mut runs = std::mem::take(&mut self.runs);
        let before = (text.len() - text.trim_start().len()) as u32;
        let text = text.trim();
        // Of the runs that begin in the white space, only the last one counts.
        let first = runs.iter().rposition(|run| run.start <= before).unwrap_or(0);
        runs.drain(..first);
        runs.iter_mut().for_each(|run| run.start = run.start.saturating_sub(before));
        runs.retain(|run| (run.start as usize) < text.len());
        if runs.first().is_some_and(|run| run.start > 0) {
            runs.insert(0, Run { start: 0, font: NO_XF });
        }
        (text.to_string(), runs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_space_and_fonts() {
        let (mut writer, mut styles) = (Writer::default(), Styles::basic());
        let font = Font::default();
        writer.push("\n  one \n two");
        writer.open("b", "font-weight:bold", &font, &mut styles);
        writer.push(" bold");
        writer.close("b");
        writer.close("i");
        writer.line_break();
        writer.line_break();
        writer.push(" last\u{a0}");
        let (text, runs) = writer.finish();
        assert_eq!(text, "one two bold\nlast");
        assert_eq!(runs, [Run { start: 0, font: NO_XF }, Run { start: 8, font: 1 }, Run { start: 13, font: NO_XF }]);
    }

    #[test]
    fn nothing_but_space() {
        let mut writer = Writer::default();
        writer.push(" \u{a0} ");
        assert!(writer.is_blank());
        assert_eq!(writer.finish().0, "");
    }
}
