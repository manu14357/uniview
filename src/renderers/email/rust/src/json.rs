//! What the page shows around the text of a message, as JSON.

use std::fmt::Write;

use crate::message::{Address, Detail, Message};

/// Everything but the HTML and the text, which are handed over as they are.
pub fn describe(message: &Message) -> String {
    let mut out = String::from("{\"subject\":");
    string(&mut out, &message.subject);
    let lists = [
        ("from", &message.from),
        ("to", &message.to),
        ("cc", &message.cc),
        ("bcc", &message.bcc),
        ("replyTo", &message.reply_to),
    ];
    for (name, list) in lists {
        let _ = write!(out, ",\"{name}\":");
        array(&mut out, list, address);
    }
    if let Some(date) = message.date {
        let _ = write!(out, ",\"date\":{date}");
    }
    out.push_str(",\"attachments\":");
    array(&mut out, &message.attachments, |out, attachment| {
        out.push_str("{\"name\":");
        string(out, &attachment.name);
        out.push_str(",\"mime\":");
        string(out, &attachment.mime);
        let _ = write!(out, ",\"size\":{},\"shown\":{}}}", attachment.size(), attachment.shown);
    });
    out.push_str(",\"details\":");
    array(&mut out, &message.details, |out, (label, detail)| {
        out.push_str("{\"label\":");
        string(out, label);
        match detail {
            Detail::Text(text) => {
                out.push_str(",\"text\":");
                string(out, text);
            }
            Detail::Time(time) => {
                let _ = write!(out, ",\"time\":{time}");
            }
            Detail::Day(day) => {
                let _ = write!(out, ",\"day\":{day}");
            }
        }
        out.push('}');
    });
    out.push_str(",\"notes\":");
    array(&mut out, &message.notes, |out, note| string(out, note));
    out.push('}');
    out
}

fn address(out: &mut String, address: &Address) {
    out.push_str("{\"name\":");
    string(out, &address.name);
    out.push_str(",\"address\":");
    string(out, &address.address);
    out.push('}');
}

fn array<T>(out: &mut String, items: &[T], write: impl Fn(&mut String, &T)) {
    out.push('[');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write(out, item);
    }
    out.push(']');
}

fn string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        let mut out = String::new();
        string(&mut out, "a\"b\\c\n\u{1}日");
        assert_eq!(out, "\"a\\\"b\\\\c\\u000a\\u0001日\"");
    }
}
