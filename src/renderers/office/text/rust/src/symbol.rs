//! Symbol fonts: they are missing on many computers, and their characters
//! have places of their own. Unicode has the same signs.

pub fn is_symbol_font(family: &str) -> bool {
    kind(family).is_some()
}

/// The Unicode character for `c` in a symbol font. `c` is the code in the
/// font, with or without the 0xF000 that Office adds to it.
pub fn symbol_to_unicode(family: &str, c: char) -> Option<char> {
    let code = match c as u32 {
        code @ 0x20..=0xff => code,
        code @ 0xf020..=0xf0ff => code - 0xf000,
        _ => return None,
    };
    let table = match kind(family)? {
        Kind::Symbol => SYMBOL,
        Kind::Wingdings => WINGDINGS,
        Kind::Dingbats => DINGBATS,
        Kind::Other(pairs) => return pairs.iter().find(|(from, _)| *from == code).map_or(Some('•'), |(_, to)| Some(*to)),
    };
    table.chars().nth(code as usize - 0x20).filter(|c| *c != MISSING)
}

/// Marks codes without a sign in the tables below.
const MISSING: char = '\u{fffd}';

enum Kind {
    Symbol,
    Wingdings,
    Dingbats,
    /// Only the signs that documents use as bullets and boxes.
    Other(&'static [(u32, char)]),
}

fn kind(family: &str) -> Option<Kind> {
    let name = family.trim();
    let is = |other: &str| name.eq_ignore_ascii_case(other);
    Some(if is("Symbol") || is("SymbolMT") || is("Symbol MT") || is("Standard Symbols PS") {
        Kind::Symbol
    } else if is("Wingdings") {
        Kind::Wingdings
    } else if is("Monotype Sorts") || is("ZapfDingbats") || is("Zapf Dingbats") || is("ITC Zapf Dingbats") {
        // The font of bullets before Wingdings came.
        Kind::Dingbats
    } else if is("Wingdings 2") {
        Kind::Other(WINGDINGS_2)
    } else if is("Wingdings 3") {
        Kind::Other(WINGDINGS_3)
    } else if is("Webdings") {
        Kind::Other(WEBDINGS)
    } else {
        return None;
    })
}

const WINGDINGS_2: &[(u32, char)] = &[
    (0x20, ' '), (0x4f, '✗'), (0x50, '✓'), (0x51, '☒'), (0x52, '☑'), (0x53, '☒'), (0x54, '☒'), (0x98, '●'), (0x99, '●'),
    (0xa1, '▪'), (0xa2, '■'), (0xa3, '□'), (0xad, '◆'), (0xae, '◆'), (0xaf, '◇'), (0xb8, '◊'),
];

const WINGDINGS_3: &[(u32, char)] = &[
    (0x20, ' '), (0x66, '←'), (0x67, '→'), (0x68, '↑'), (0x69, '↓'), (0x70, '▲'), (0x71, '▼'), (0x72, '△'), (0x73, '▽'),
    (0x74, '◀'), (0x75, '▶'), (0x76, '◁'), (0x77, '▷'), (0x78, '◣'), (0x79, '◢'), (0x7a, '◤'), (0x7b, '◥'), (0x7c, '◂'),
    (0x7d, '▸'), (0x7e, '▴'), (0x80, '▾'),
];

const WEBDINGS: &[(u32, char)] = &[
    (0x20, ' '), (0x33, '◀'), (0x34, '▶'), (0x35, '▲'), (0x36, '▼'), (0x61, '✔'), (0x63, '□'), (0x67, '■'), (0x6e, '●'),
    (0x72, '✖'),
];

// One character per code from 0x20 to 0xFF; � has no sign. Where Unicode has
// a newer sign that few fonts know, the older one that looks like it is used.

const SYMBOL: &str = concat!(
    " !∀#∃%&∋()∗+,−./0123456789:;<=>?",
    "≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_",
    "‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼�",
    "��������������������������������",
    "€ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵",
    "ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓",
    "◊〈®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪�〉∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭�",
);

const WINGDINGS: &str = concat!(
    " ✎✂✁👓🕭📖🕯☎✆✉🖃📪📫📬📭📁📂📄🗏🗐🗄⌛⌨🖰🖲🖳🖴💾🖬✇✍",
    "🖎✌👌👍👎☜☞☝☟✋☺😐☹💣☠⚑🏱✈☼💧❄🕆✞🕈✠✡☪☯ॐ☸♈♉",
    "♊♋♌♍♎♏♐♑♒♓🙰&●❍■□❐❑❒⬧⧫◆❖⬥⌧⍓⌘❀✿❝❞�",
    "⓪①②③④⑤⑥⑦⑧⑨⑩⓿❶❷❸❹❺❻❼❽❾❿🙢🙠🙡🙣🙞🙜🙝🙟·•",
    " ○⭕🞈◉◎⭘▪◻▴✦★✶✴✹✵⯐⌖⟡⌑⯑✪✰🕐🕑🕒🕓🕔🕕🕖🕗🕘",
    "🕙🕚🕛⮰⮱⮲⮳⮴⮵⮶⮷🙪🙫🙕🙔🙗🙖🙐🙑🙒🙓⌫⌦⮘➢⮙⮛➲⮊⮉⮋←",
    "→↑↓↖↗↙↘⬅➔⬆⬇⬉⬈⬋⬊⇦⇨⇧⇩⬄⇳⬁⬀⬃⬂▫▫✗✔☒☑⊞",
);

const DINGBATS: &str = concat!(
    " ✁✂✃✄☎✆✇✈✉☛☞✌✍✎✏✐✑✒✓✔✕✖✗✘✙✚✛✜✝✞✟",
    "✠✡✢✣✤✥✦✧★✩✪✫✬✭✮✯✰✱✲✳✴✵✶✷✸✹✺✻✼✽✾✿",
    "❀❁❂❃❄❅❆❇❈❉❊❋●❍■❏❐❑❒▲▼◆❖◗❘❙❚❛❜❝❞�",
    "��������������������������������",
    "�❡❢❣❤❥❦❧♣♦♥♠①②③④⑤⑥⑦⑧⑨⑩❶❷❸❹❺❻❼❽❾❿",
    "➀➁➂➃➄➅➆➇➈➉➊➋➌➍➎➏➐➑➒➓➔→↔↕➘➙➚➛➜➝➞➟",
    "➠➡➢➣➤➥➦➧➨➩➪➫➬➭➮➯�➱➲➳➴➵➶➷➸➹➺➻➼➽➾�",
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_is_complete() {
        for table in [SYMBOL, WINGDINGS, DINGBATS] {
            assert_eq!(table.chars().count(), 224);
        }
    }

    #[test]
    fn the_usual_bullets() {
        let all = [
            ("Symbol", '\u{f0b7}', '•'), ("Symbol", 'a', 'α'), ("symbol", '\u{f0de}', '⇒'),
            ("Wingdings", '\u{f0a7}', '▪'), ("Wingdings", '\u{f0d8}', '➢'), ("Wingdings", '\u{f0fc}', '✔'),
            ("Wingdings", '\u{f0e0}', '→'), ("Wingdings", '\u{f0a8}', '◻'), ("Wingdings", '\u{f0fe}', '☑'),
            ("Monotype Sorts", '\u{f06c}', '●'), ("Monotype Sorts", 'n', '■'), ("ZapfDingbats", '4', '✔'),
            ("monotype sorts", '\u{b6}', '❶'), ("Monotype Sorts", '\u{d4}', '➔'), ("Monotype Sorts", '\u{a1}', '❡'),
            ("Wingdings 2", '\u{f052}', '☑'), ("Wingdings 3", '\u{f07d}', '▸'), ("Webdings", '\u{f034}', '▶'),
        ];
        for (family, code, sign) in all {
            assert_eq!(symbol_to_unicode(family, code), Some(sign), "{family} {code:?}");
        }
        assert_eq!(symbol_to_unicode("Arial", 'a'), None);
        assert_eq!(symbol_to_unicode("Wingdings", '漢'), None);
        assert_eq!(symbol_to_unicode("Monotype Sorts", '\u{2022}'), None);
    }
}
