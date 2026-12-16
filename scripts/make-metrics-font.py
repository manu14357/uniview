"""Write cad-engine/fonts/uv-metrics.ttf, a TrueType font with widths only.

The CAD engine draws text whose characters its stroke font lacks (Japanese,
Chinese, Korean, full-width Latin) in the browser instead. caddyrust lays that
text out with TrueType advances, so it gets this font: no outlines, half-width
advances (0.5 em) for Latin and half-width katakana, full width (1 em) for
everything else. Those are the cell widths of Japanese bigfont drawings and
of MS Gothic, which the browser uses to draw the text.

Needs fontTools:  python -m pip install fonttools
Run:              python scripts/make-metrics-font.py
"""

from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

EM = 1000
HALF = [*range(0x20, 0x7F), *range(0xA0, 0x100), *range(0xFF61, 0xFFA0)]


def empty_glyph():
    return TTGlyphPen(None).glyph()


def main():
    out = Path(__file__).resolve().parent.parent / "cad-engine" / "fonts" / "uv-metrics.ttf"
    builder = FontBuilder(EM, isTTF=True)
    builder.setupGlyphOrder([".notdef", "half"])
    builder.setupCharacterMap({code: "half" for code in HALF})
    builder.setupGlyf({".notdef": empty_glyph(), "half": empty_glyph()})
    # Characters without a cmap entry use .notdef: one full em.
    builder.setupHorizontalMetrics({".notdef": (EM, 0), "half": (EM // 2, 0)})
    builder.setupHorizontalHeader(ascent=880, descent=-120)
    builder.setupNameTable({"familyName": "UniView Metrics", "styleName": "Regular"})
    builder.setupOS2(sTypoAscender=880, sTypoDescender=-120, usWinAscent=880, usWinDescent=120)
    builder.setupPost()
    out.parent.mkdir(parents=True, exist_ok=True)
    builder.save(str(out))
    print(f"wrote {out} ({out.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
