//! Shapes of older files, by their number, and the paths of VML.

use crate::model::{PathStep, ShapeKind};

/// The shape with this number (`mso-spt`). `None`: one that brings its own path.
pub fn kind_of_type(number: u32) -> Option<ShapeKind> {
    let name = match number {
        1 | 75 | 109 | 202 => return Some(ShapeKind::Rect),
        2 | 176 => return Some(ShapeKind::RoundRect(0.167)),
        3 => return Some(ShapeKind::Ellipse),
        20 | 32 => return Some(ShapeKind::Line),
        // Lines of text: the text is drawn, not the shape.
        24..=31 | 136..=175 => return Some(ShapeKind::None),
        4 => "diamond",
        5 => "triangle",
        6 => "rtTriangle",
        7 => "parallelogram",
        8 => "trapezoid",
        9 => "hexagon",
        10 => "octagon",
        11 => "mathPlus",
        12 => "star5",
        13 => "rightArrow",
        15 => "homePlate",
        16 => "cube",
        19 => "arc",
        21 => "plaque",
        22 => "can",
        23 => "donut",
        33 => "bentConnector2",
        34 => "bentConnector3",
        35 => "bentConnector4",
        36 => "bentConnector5",
        37 => "curvedConnector2",
        38 => "curvedConnector3",
        39 => "curvedConnector4",
        40 => "curvedConnector5",
        41 => "callout1",
        42 => "callout2",
        43 => "callout3",
        44 => "accentCallout1",
        45 => "accentCallout2",
        46 => "accentCallout3",
        47 => "borderCallout1",
        48 => "borderCallout2",
        49 => "borderCallout3",
        50 => "accentBorderCallout1",
        51 => "accentBorderCallout2",
        52 => "accentBorderCallout3",
        53 => "ribbon",
        54 => "ribbon2",
        55 => "chevron",
        56 => "pentagon",
        57 => "noSmoking",
        58 => "star8",
        59 => "star16",
        60 => "star32",
        61 => "wedgeRectCallout",
        62 => "wedgeRoundRectCallout",
        63 => "wedgeEllipseCallout",
        64 => "wave",
        65 => "foldedCorner",
        66 => "leftArrow",
        67 => "downArrow",
        68 => "upArrow",
        69 => "leftRightArrow",
        70 => "upDownArrow",
        71 => "irregularSeal1",
        72 => "irregularSeal2",
        73 => "lightningBolt",
        74 => "heart",
        76 => "quadArrow",
        77 => "leftArrowCallout",
        78 => "rightArrowCallout",
        79 => "upArrowCallout",
        80 => "downArrowCallout",
        81 => "leftRightArrowCallout",
        82 => "upDownArrowCallout",
        83 => "quadArrowCallout",
        84 => "bevel",
        85 => "leftBracket",
        86 => "rightBracket",
        87 => "leftBrace",
        88 => "rightBrace",
        89 => "leftUpArrow",
        90 => "bentUpArrow",
        91 => "bentArrow",
        92 => "star24",
        93 => "stripedRightArrow",
        94 => "notchedRightArrow",
        95 => "blockArc",
        96 => "smileyFace",
        97 => "verticalScroll",
        98 => "horizontalScroll",
        99 => "circularArrow",
        101 => "uturnArrow",
        102 => "curvedRightArrow",
        103 => "curvedLeftArrow",
        104 => "curvedUpArrow",
        105 => "curvedDownArrow",
        106 => "cloudCallout",
        107 => "ellipseRibbon",
        108 => "ellipseRibbon2",
        110 => "flowChartDecision",
        111 => "flowChartInputOutput",
        112 => "flowChartPredefinedProcess",
        113 => "flowChartInternalStorage",
        114 => "flowChartDocument",
        115 => "flowChartMultidocument",
        116 => "flowChartTerminator",
        117 => "flowChartPreparation",
        118 => "flowChartManualInput",
        119 => "flowChartManualOperation",
        120 => "flowChartConnector",
        121 => "flowChartPunchedCard",
        122 => "flowChartPunchedTape",
        123 => "flowChartSummingJunction",
        124 => "flowChartOr",
        125 => "flowChartCollate",
        126 => "flowChartSort",
        127 => "flowChartExtract",
        128 => "flowChartMerge",
        130 => "flowChartOnlineStorage",
        131 => "flowChartMagneticTape",
        132 => "flowChartMagneticDisk",
        133 => "flowChartMagneticDrum",
        134 => "flowChartDisplay",
        135 => "flowChartDelay",
        177 => "flowChartOffpageConnector",
        183 => "sun",
        184 => "moon",
        185 => "bracketPair",
        186 => "bracePair",
        187 => "star4",
        188 => "doubleWave",
        _ => return None,
    };
    Some(ShapeKind::Preset(name.into()))
}

/// A VML path with plain numbers. Paths with formulas (`@3`, `#0`) are not read.
pub fn vml_path(path: &str, size: (f32, f32)) -> Option<Vec<PathStep>> {
    if path.contains(['@', '#']) || size.0 == 0.0 || size.1 == 0.0 {
        return None;
    }
    let mut steps = Vec::new();
    let mut at = (0.0f32, 0.0f32);
    let mut rest = path;
    while !rest.is_empty() && steps.len() < 100_000 {
        let letters = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let (command, tail) = rest.split_at(letters);
        if command.is_empty() {
            rest = &rest[rest.chars().next()?.len_utf8()..];
            continue;
        }
        let end = tail.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(tail.len());
        let (arguments, next) = tail.split_at(end);
        rest = next;
        // An empty place between two commas is 0.
        let numbers: Vec<f32> = if arguments.trim().is_empty() {
            Vec::new()
        } else {
            arguments.trim().split([',', ' ']).map(|n| n.parse().unwrap_or(0.0)).collect()
        };
        let point = |p: (f32, f32)| (p.0 / size.0, p.1 / size.1);
        // A command may be written directly behind `x` or `e`.
        for (i, letter) in command.char_indices() {
            let numbers: &[f32] = if i + 1 == command.len() { &numbers } else { &[] };
            match letter {
                'm' | 't' => {
                    let p = (numbers.first().copied().unwrap_or(0.0), numbers.get(1).copied().unwrap_or(0.0));
                    at = if letter == 't' { (at.0 + p.0, at.1 + p.1) } else { p };
                    steps.push(PathStep::Move(point(at).0, point(at).1));
                }
                'l' | 'r' => {
                    for p in numbers.chunks(2) {
                        let p = (p[0], p.get(1).copied().unwrap_or(0.0));
                        at = if letter == 'r' { (at.0 + p.0, at.1 + p.1) } else { p };
                        steps.push(PathStep::Line(point(at).0, point(at).1));
                    }
                }
                'c' | 'v' => {
                    for p in numbers.chunks_exact(6) {
                        let base = if letter == 'v' { at } else { (0.0, 0.0) };
                        let [a, b, c] = [0, 2, 4].map(|i| (base.0 + p[i], base.1 + p[i + 1]));
                        at = c;
                        let [a, b, c] = [a, b, c].map(point);
                        steps.push(PathStep::Cubic([a.0, a.1, b.0, b.1, c.0, c.1]));
                    }
                }
                'x' => steps.push(PathStep::Close),
                _ => {}
            }
        }
    }
    (steps.len() > 1).then_some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let steps = vml_path("m,l10,20r-5,c0,0,5,5,10,10xe", (10.0, 20.0)).unwrap();
        assert_eq!(steps[..3], [PathStep::Move(0.0, 0.0), PathStep::Line(1.0, 1.0), PathStep::Line(0.5, 1.0)]);
        assert_eq!(steps[4], PathStep::Close);
        assert_eq!(vml_path("m@0,l", (1.0, 1.0)), None);
        assert_eq!(vml_path("é,,", (1.0, 1.0)), None);
        assert_eq!(vml_path("m0,0l1,1", (0.0, 1.0)), None);
    }
}
