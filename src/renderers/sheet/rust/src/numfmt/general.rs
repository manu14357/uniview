//! The General format: a number in at most 11 characters, or fewer in a narrow cell.

use super::Decimal;

/// Show `v` as Excel does in a cell that is wide enough.
pub fn general(v: f64) -> String {
    let text = size(Decimal::new(v));
    if v < 0.0 && text != "0" {
        format!("-{text}")
    } else {
        text
    }
}

fn size(mut d: Decimal) -> String {
    let e = d.exponent();
    if (-4..=10).contains(&e) {
        // Up to ten digits, or eleven when there is no point among them.
        d.round_significant(match e {
            ..0 => 10 + e,
            10 => 11,
            _ => 10,
        });
        if d.exponent() <= 10 {
            return d.plain();
        }
    } else if (-9..-4).contains(&e) {
        // Short ones are written out: 0.00001.
        let plain = d.plain();
        if plain.len() <= 11 {
            return plain;
        }
    }
    d.round_significant(6);
    d.scientific()
}

/// Show `v` in a narrow cell: `fits` tells whether a text has room. `None`
/// when not even the shortest form has, and the cell shows `####`.
pub fn fit(v: f64, fits: impl Fn(&str) -> bool) -> Option<String> {
    let widest = general(v);
    if fits(&widest) {
        return Some(widest);
    }
    let sign = if v < 0.0 { "-" } else { "" };
    let exact = Decimal::new(v);
    if let Some((whole, part)) = widest.split_once('.').filter(|_| !widest.contains('E')) {
        // Digits behind the point go first. A small number keeps at least one that counts.
        let zeros = part.len() - part.trim_start_matches('0').len();
        let least = if whole.trim_start_matches('-') == "0" { zeros as i32 + 1 } else { 0 };
        for places in (least..part.len() as i32).rev() {
            let mut d = exact.clone();
            d.round(places);
            let text = format!("{sign}{}", d.plain());
            if fits(&text) {
                return Some(text);
            }
        }
    }
    for digits in (1..6).rev() {
        let mut d = exact.clone();
        d.round_significant(digits);
        let text = format!("{sign}{}", d.scientific());
        if fits(&text) {
            return Some(text);
        }
    }
    (v.abs() < 0.5 && fits("0")).then(|| "0".to_string())
}
