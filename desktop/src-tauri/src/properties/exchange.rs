//! Files that programs exchange models with, and mails: all have a head in plain text.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::{time_of, Groups};

fn time_or_text(groups: &mut Groups, title: &'static str, name: &str, value: &str) {
    match time_of(value) {
        Some(at) => groups.time(title, name, at),
        None => groups.add(title, name, value),
    }
}

/// `FILE_NAME('pump.stp','2019-07-23T11:25:20',('Ada'),('Works'),'preprocessor','CAD 5','');`
pub fn step(start: &[u8], groups: &mut Groups) -> Option<()> {
    const TITLE: &str = "STEP";
    let text = String::from_utf8_lossy(start);
    let entry = |name: &str| text.find(&format!("{name}(")).or_else(|| text.find(&format!("{name} ("))).map(|at| arguments(&text[at + name.len()..]));
    if let Some(about) = entry("FILE_DESCRIPTION") {
        groups.add(TITLE, "Description", about.first()?);
    }
    if let Some(name) = entry("FILE_NAME") {
        for (i, label) in ["File name", "Created", "Author", "Organization", "Translator", "Program", "Released by"].iter().enumerate() {
            let value = name.get(i).map(String::as_str).unwrap_or_default();
            if *label == "Created" {
                time_or_text(groups, TITLE, label, value);
            } else if !matches!(value.to_lowercase().as_str(), "unknown" | "author" | "none") {
                groups.add(TITLE, label, value);
            }
        }
    }
    if let Some(schema) = entry("FILE_SCHEMA") {
        groups.add(TITLE, "Schema", schema.first()?.split(['{', ' ']).next()?);
    }
    let product = text.find("PRODUCT('").or_else(|| text.find("PRODUCT ('"));
    if let Some(at) = product {
        groups.add(TITLE, "Product", arguments(&text[at + 7..]).first()?);
    }
    Some(())
}

/// The texts between the brackets that follow. Those in a list of their own are put together.
fn arguments(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut now = String::new();
    let mut depth = 0;
    let mut letters = text.chars().peekable();
    let mut is_text = false;
    while let Some(letter) = letters.next() {
        match letter {
            '\'' if is_text && letters.peek() == Some(&'\'') => now.push(letters.next().unwrap()),
            '\'' => is_text = !is_text,
            '\r' | '\n' => {}
            _ if is_text => now.push(letter),
            '(' => depth += 1,
            ')' if depth == 1 => {
                all.push(unescaped(&now));
                break;
            }
            ')' => depth -= 1,
            ',' if depth == 1 => all.push(unescaped(&std::mem::take(&mut now))),
            ',' if !now.is_empty() => now.push_str(", "),
            _ => {}
        }
    }
    all
}

/// STEP writes other letters as `\X2\00E4\X0\` or `\X\E4`, and a backslash twice.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (codes, size, end) = if let Some(codes) = rest.strip_prefix("\\X2\\") {
            let Some(end) = codes.find("\\X0\\") else { break };
            (&codes[..end], 4, 4 + end + 4)
        } else if let Some(codes) = rest.strip_prefix("\\X\\").and_then(|codes| codes.get(..2)) {
            (codes, 2, 5)
        } else {
            out.push('\\');
            rest = rest.strip_prefix("\\\\").unwrap_or(&rest[1..]);
            continue;
        };
        let numbers: Vec<u16> = codes.as_bytes().chunks(size).filter_map(|code| u16::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok()).collect();
        out.push_str(&String::from_utf16_lossy(&numbers));
        rest = &rest[end..];
    }
    out + rest
}

/// The global section: lines that end with `G` and their number hold one list, where texts are like `4Hpump`.
pub fn iges(start: &[u8], groups: &mut Groups) -> Option<()> {
    const TITLE: &str = "IGES";
    let lines = start.split(|b| *b == b'\n').filter(|line| line.get(72) == Some(&b'G'));
    let text: Vec<u8> = lines.flat_map(|line| &line[..72]).copied().collect();
    let mut values: Vec<String> = Vec::new();
    let mut at = 0;
    let (mut comma, mut end) = (b',', b';');
    while at < text.len() {
        let digits = text[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        let mut value = String::new();
        if digits > 0 && text.get(at + digits) == Some(&b'H') {
            let length: usize = std::str::from_utf8(&text[at..at + digits]).ok()?.parse().ok()?;
            let from = at + digits + 1;
            let bytes = text.get(from..from.checked_add(length)?)?;
            value = String::from_utf8_lossy(bytes).into_owned();
            at = from + length;
        }
        let stop = text[at..].iter().position(|b| *b == comma || *b == end)? + at;
        value.push_str(String::from_utf8_lossy(&text[at..stop]).trim());
        // The first two say which signs stand between the values and at the end.
        match values.len() {
            0 if value.len() == 1 => comma = value.as_bytes()[0],
            1 if value.len() == 1 => end = value.as_bytes()[0],
            _ => {}
        }
        values.push(value);
        if text[stop] == end && values.len() > 2 {
            break;
        }
        at = stop + 1;
    }
    for (i, label) in [(2, "Product"), (3, "File name"), (4, "Program"), (5, "Translator"), (11, "Product for the receiver"), (14, "Units"), (17, "Created"), (20, "Author"), (21, "Organization"), (24, "Last changed")] {
        let value = values.get(i).map(String::as_str).unwrap_or_default();
        match label {
            "Created" | "Last changed" => time_or_text(groups, TITLE, label, &with_century(value)),
            _ => groups.add(TITLE, label, value),
        }
    }
    Some(())
}

/// Old files write years with two digits: `990412.101500`.
fn with_century(value: &str) -> String {
    match value.split('.').next() {
        Some(day) if day.len() == 6 => format!("{}{value}", if day < "70" { "20" } else { "19" }),
        _ => value.to_string(),
    }
}

/// `APPL=SolidWorks 2019;DATE=…;` in lines before the data.
pub fn parasolid(start: &[u8], groups: &mut Groups) -> Option<()> {
    let text = String::from_utf8_lossy(start);
    let end = text.find("END_OF_HEADER").unwrap_or(0);
    let head = text[..end].replace(['\r', '\n'], "");
    for part in head.split(';') {
        let Some((key, value)) = part.split_once('=') else { continue };
        let name = match key.rsplit('*').next()?.trim() {
            "APPL" => "Program",
            "FILE" => "File name",
            "USER" => "Author",
            "SITE" => "Place",
            "DATE" => "Created",
            "SCH" => "Schema",
            _ => continue,
        };
        if !value.trim().eq_ignore_ascii_case("unknown") {
            groups.add("Parasolid", name, value);
        }
    }
    Some(())
}

pub fn gltf(path: &Path, start: &[u8], groups: &mut Groups) -> Option<()> {
    /// The list of what is in a file. The data comes after it, or is in other files.
    const LARGEST: u64 = 64 << 20;
    let mut file = File::open(path).ok()?;
    let mut json = Vec::new();
    if start.starts_with(b"glTF") {
        let length = u32::from_le_bytes(start.get(12..16)?.try_into().ok()?);
        std::io::copy(&mut file.by_ref().take(20), &mut std::io::sink()).ok()?;
        file.take(u64::from(length).min(LARGEST)).read_to_end(&mut json).ok()?;
    } else {
        file.take(LARGEST).read_to_end(&mut json).ok()?;
    }
    let all: serde_json::Value = serde_json::from_slice(&json).ok()?;
    let asset = all.get("asset")?;
    for (key, name) in [("generator", "Program"), ("copyright", "Copyright"), ("version", "glTF version")] {
        groups.add("glTF", name, asset.get(key).and_then(|value| value.as_str()).unwrap_or_default());
    }
    for (key, value) in asset.get("extras").and_then(|extras| extras.as_object()).into_iter().flatten() {
        groups.add("glTF", key, value.as_str().unwrap_or_default());
    }
    Some(())
}

/// The first lines of a mail, up to an empty one. A line that starts with a space goes on with the one before.
pub fn mail(start: &[u8], groups: &mut Groups) -> Option<()> {
    let text = String::from_utf8_lossy(start);
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match line {
            "" if lines.is_empty() => {}
            "" => break,
            _ if line.starts_with([' ', '\t']) => {
                let last = lines.last_mut()?;
                last.push(' ');
                last.push_str(line.trim_start());
            }
            _ => lines.push(line.to_string()),
        }
    }
    for (key, name) in [("subject", "Subject"), ("from", "From"), ("to", "To"), ("cc", "Copy to"), ("date", "Date"), ("x-mailer", "Program"), ("user-agent", "Program")] {
        let value = lines.iter().find_map(|line| line.split_once(':').filter(|(own, _)| own.eq_ignore_ascii_case(key)));
        // Letters that are packed for the way are only shown by the viewer.
        if let Some((_, value)) = value.filter(|(_, value)| !value.contains("=?")) {
            groups.add("Mail", name, value);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::text;
    use super::*;

    #[test]
    fn reads_the_head_of_a_step_file() {
        let file = b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Pump, large'),'2;1');\nFILE_NAME('G\\X2\\00E4\\X0\\rtner''s.stp','2019-07-23T11:25:20',('Ada','Grace'),(''),\n'ST-DEVELOPER v16','SOLIDWORKS 2017','');\nFILE_SCHEMA(('AP214 { 1 0 }'));\nENDSEC;DATA;#7=PRODUCT('PMP-0042','Pump','',(#8));";
        let mut groups = Groups::default();
        step(file, &mut groups).unwrap();
        let value = |name| text(&groups.0, "STEP", name);
        assert_eq!(value("File name"), Some("Gärtner's.stp"));
        assert_eq!(value("Author"), Some("Ada, Grace"));
        assert_eq!(value("Program"), Some("SOLIDWORKS 2017"));
        assert_eq!((value("Schema"), value("Product"), value("Organization")), (Some("AP214"), Some("PMP-0042"), None));
    }

    #[test]
    fn backslashes_in_texts_of_step() {
        assert_eq!(unescaped(r"C:\\Data\\X2\\pump.stp"), r"C:\Data\X2\pump.stp");
        // Many programs write them once, although they should not.
        assert_eq!(unescaped(r"C:\Xtra\pump \X\E4.stp"), r"C:\Xtra\pump ä.stp");
    }

    #[test]
    fn reads_the_global_section_of_an_iges_file() {
        let global = "1H,,1H;,4Hpump,8Hpump.igs,5HCAD 5,3H1.0,32,38,6,308,15,4Hpump,1.0,2,2HMM,1,0.01,15H20190723.112520,0.001,100.0,3HAda,5HWorks,11,0;";
        let mut file = String::new();
        for (i, part) in global.as_bytes().chunks(72).enumerate() {
            file += &format!("{:<72}G{:>7}\n", std::str::from_utf8(part).unwrap(), i + 1);
        }
        let mut groups = Groups::default();
        iges(file.as_bytes(), &mut groups).unwrap();
        assert_eq!(text(&groups.0, "IGES", "File name"), Some("pump.igs"));
        assert_eq!(text(&groups.0, "IGES", "Author"), Some("Ada"));
        assert_eq!(text(&groups.0, "IGES", "Units"), Some("MM"));
        assert_eq!(with_century("990412.101500"), "19990412.101500");
    }

    #[test]
    fn reads_mails_and_parasolid() {
        let mut groups = Groups::default();
        mail(b"From: Ada <ada@example.com>\r\nSubject: Offer\r\n for pumps\r\n\r\nSubject: no\r\n", &mut groups).unwrap();
        assert_eq!(text(&groups.0, "Mail", "Subject"), Some("Offer for pumps"));
        parasolid(b"**PART1;\r\nMC=x;\r\n**PART2;\r\nSCH=SCH_1;\r\nAPPL=SolidWorks 2019;\r\nFILE=unknown;**END_OF_HEADER***", &mut groups).unwrap();
        assert_eq!(text(&groups.0, "Parasolid", "Program"), Some("SolidWorks 2019"));
        assert_eq!(text(&groups.0, "Parasolid", "File name"), None);
    }
}
