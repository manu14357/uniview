//! The shapes that old files know by a number, as the presets of new ones.
//! Their yellow handles are measured in another way.

/// By their number, from 1. Empty: text on a path, or without a counterpart.
const NAMES: [&str; 202] = [
    "rect", "roundRect", "ellipse", "diamond", "triangle", "rtTriangle", "parallelogram", "trapezoid", "hexagon", "octagon",
    "plus", "star5", "rightArrow", "rightArrow", "homePlate", "cube", "wedgeRoundRectCallout", "star16", "arc", "line",
    "plaque", "can", "donut", "", "", "", "", "", "", "",
    "", "straightConnector1", "bentConnector2", "bentConnector3", "bentConnector4", "bentConnector5", "curvedConnector2",
    "curvedConnector3", "curvedConnector4", "curvedConnector5",
    "callout1", "callout2", "callout3", "accentCallout1", "accentCallout2", "accentCallout3", "borderCallout1", "borderCallout2",
    "borderCallout3", "accentBorderCallout1",
    "accentBorderCallout2", "accentBorderCallout3", "ribbon", "ribbon2", "chevron", "pentagon", "noSmoking", "star8", "star16",
    "star32",
    "wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout", "wave", "foldedCorner", "leftArrow", "downArrow",
    "upArrow", "leftRightArrow", "upDownArrow",
    "irregularSeal1", "irregularSeal2", "lightningBolt", "heart", "rect", "quadArrow", "leftArrowCallout", "rightArrowCallout",
    "upArrowCallout", "downArrowCallout",
    "leftRightArrowCallout", "upDownArrowCallout", "quadArrowCallout", "bevel", "leftBracket", "rightBracket", "leftBrace",
    "rightBrace", "leftUpArrow", "bentUpArrow",
    "bentArrow", "star24", "stripedRightArrow", "notchedRightArrow", "blockArc", "smileyFace", "verticalScroll",
    "horizontalScroll", "circularArrow", "circularArrow",
    "uturnArrow", "curvedRightArrow", "curvedLeftArrow", "curvedUpArrow", "curvedDownArrow", "cloudCallout", "ellipseRibbon",
    "ellipseRibbon2", "flowChartProcess", "flowChartDecision",
    "flowChartInputOutput", "flowChartPredefinedProcess", "flowChartInternalStorage", "flowChartDocument",
    "flowChartMultidocument", "flowChartTerminator", "flowChartPreparation", "flowChartManualInput", "flowChartManualOperation",
    "flowChartConnector",
    "flowChartPunchedCard", "flowChartPunchedTape", "flowChartSummingJunction", "flowChartOr", "flowChartCollate", "flowChartSort",
    "flowChartExtract", "flowChartMerge", "flowChartOfflineStorage", "flowChartOnlineStorage",
    "flowChartMagneticTape", "flowChartMagneticDisk", "flowChartMagneticDrum", "flowChartDisplay", "flowChartDelay", "", "", "",
    "", "",
    "", "", "", "", "", "", "", "", "", "",
    "", "", "", "", "", "", "", "", "", "",
    "", "", "", "", "", "", "", "", "", "",
    "", "", "", "", "", "flowChartAlternateProcess", "flowChartOffpageConnector", "callout1", "accentCallout1", "borderCallout1",
    "accentBorderCallout1", "leftRightUpArrow", "sun", "moon", "bracketPair", "bracePair", "star4", "doubleWave",
    "actionButtonBlank", "actionButtonHome",
    "actionButtonHelp", "actionButtonInformation", "actionButtonForwardNext", "actionButtonBackPrevious", "actionButtonEnd",
    "actionButtonBeginning", "actionButtonReturn", "actionButtonDocument", "actionButtonSound", "actionButtonMovie",
    "rect", "rect",
];

pub fn name(kind: u16) -> Option<&'static str> {
    NAMES.get(usize::from(kind).checked_sub(1)?).copied().filter(|name| !name.is_empty())
}

/// Whether the shape is text that follows a path ("WordArt").
pub fn is_word_art(kind: u16) -> bool {
    matches!(kind, 24..=31 | 136..=175)
}

/// Old trapezoids stand on their shorter side.
pub fn is_upside_down(kind: u16) -> bool {
    kind == 8
}

const NAMED: [&str; 8] = ["adj1", "adj2", "adj3", "adj4", "adj5", "adj6", "adj7", "adj8"];

/// The handles of shape `kind` in a box of this size as new files have them.
/// `handle` gives one of the old handles, if the file moved it.
pub fn handles(kind: u16, width: f32, height: f32, handle: impl Fn(u16) -> Option<i32>) -> Vec<(&'static str, f64)> {
    let least = width.min(height).max(1e-3);
    let (wide, high) = (f64::from(width / least), f64::from(height / least));
    // Most count to 21600 from one edge to the other.
    let at = |i: u16, usual: i32| f64::from(handle(i).unwrap_or(usual)) / 21600.0;
    let degrees = |i: u16, usual: i32| (f64::from(handle(i).unwrap_or(usual << 16)) / 65536.0).rem_euclid(360.0) * 60_000.0;
    let one = |value: f64| vec![("adj", value * 100_000.0)];
    let list = |values: &[f64]| NAMED.into_iter().zip(values.iter().map(|value| value * 100_000.0)).collect();
    // How thick an arrow is, and how long its head: handles `x` and `y`.
    let arrow = |shaft: f64, head: f64| list(&[1.0 - 2.0 * shaft, head]);
    match kind {
        2 | 21 | 185 => one(at(0, 3600)),
        5 => one(at(0, 10800)),
        7..=9 => one(at(0, 5400) * wide),
        10 => one(at(0, 6326)),
        11 | 16 | 23 | 183 => one(at(0, 5400)),
        22 => one(at(0, 5400) * high),
        13 => arrow(at(1, 5400), (1.0 - at(0, 16200)) * wide),
        93 | 94 => arrow(at(1, 5400), (1.0 - at(0, 16200)) * wide),
        66 => arrow(at(1, 5400), at(0, 5400) * wide),
        67 => arrow(at(1, 5400), (1.0 - at(0, 16200)) * high),
        68 => arrow(at(1, 5400), at(0, 5400) * high),
        69 => arrow(at(1, 5400), at(0, 4320) * wide),
        70 => arrow(at(0, 5400), at(1, 4320) * high),
        76 => list(&[1.0 - 2.0 * at(1, 8640), 0.5 - at(0, 6480), at(2, 4320)]),
        15 | 55 => one((1.0 - at(0, 16200)) * wide),
        65 => one(1.0 - at(0, 18900)),
        84 | 57 | 97 | 98 => one(at(0, 2700)),
        85 | 86 | 186 => one(at(0, 1800) * if kind == 186 { 1.0 } else { high }),
        87 | 88 => list(&[at(0, 1800) * high, at(1, 10800)]),
        96 => one(at(0, 17520) - 0.764_58),
        184 => one(at(0, 10800)),
        187 => one((0.5 - at(0, 8100)).max(0.0)),
        58 => one((0.5 - at(0, 2538)).max(0.0)),
        18 | 59 | 60 | 92 => one((0.5 - at(0, 2700)).max(0.0)),
        17 | 61 | 62 | 63 | 106 => list(&[at(0, 1350) - 0.5, at(1, 25920) - 0.5]),
        64 => list(&[at(0, 2809), at(1, 10800) - 0.5]),
        188 => list(&[at(0, 1404), at(1, 10800) - 0.5]),
        53 => list(&[at(1, 2700), 1.0 - 2.0 * at(0, 5400)]),
        54 => list(&[1.0 - at(1, 18900), 1.0 - 2.0 * at(0, 5400)]),
        19 => vec![("adj1", degrees(0, -90)), ("adj2", degrees(1, 0))],
        95 => {
            let start = degrees(0, 180);
            vec![("adj1", start), ("adj2", (540.0 * 60_000.0 - start).rem_euclid(21_600_000.0)), ("adj3", (0.5 - at(1, 5400)) * 100_000.0)]
        }
        34..=36 | 38..=40 => list(&[at(0, 10800), at(1, 10800), at(2, 10800)]),
        // Lines from the box to a point: the far end comes first in old files.
        41 | 44 | 47 | 50 | 178..=181 => callout(&at, &[-8280, 24300, -1800, 4050]),
        42 | 45 | 48 | 51 => callout(&at, &[-10080, 24300, -3600, 4050, -1800, 4050]),
        43 | 46 | 49 | 52 => callout(&at, &[-1800, 24400, -3600, 21600, -3600, 4050, -1800, 4050]),
        _ => Vec::new(),
    }
}

fn callout(at: &impl Fn(u16, i32) -> f64, usual: &[i32]) -> Vec<(&'static str, f64)> {
    let points = usual.len() as u16 / 2;
    let values = (0..points).rev().flat_map(|i| {
        let side = |i: u16| at(i, usual[usize::from(i)]) * 100_000.0;
        [side(i * 2 + 1), side(i * 2)]
    });
    NAMED.into_iter().zip(values.collect::<Vec<_>>()).collect()
}
