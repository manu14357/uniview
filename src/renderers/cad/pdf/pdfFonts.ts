import { utf16Hex, type PdfFile } from './pdfFile';
import type { GlyphOutline, GlyphReader } from './glyphOutline';
import type { CadLabel } from '../protocol';

/** Codes of one font. Code 0 stays free: some readers take it for "no character". */
const CODES = 255;

/** Scripts whose letters join or change places: such text is kept in one piece. */
const JOINED = /[\u0590-\u08ff\u0900-\u109f\u1780-\u17ff\ufb1d-\ufdff\ufe70-\ufefc]/;

interface Glyph {
  text: string;
  outline: GlyphOutline;
}

/** A piece of text in one font: the font's number and the codes in hexadecimal. */
export interface FontRun {
  font: number;
  codes: string;
}

/** Characters as a reader sees them: with their accents, and pairs of code units whole. */
function pieces(text: string): string[] {
  if (JOINED.test(text)) return [text];
  if (typeof Intl !== 'undefined' && 'Segmenter' in Intl) {
    return Array.from(new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(text), (part) => part.segment);
  }
  return Array.from(text);
}

/**
 * Fonts made of the characters a page uses, each drawn as an outline. The
 * fonts every PDF reader has cover Latin only, and the ones of the computer
 * cannot be read from a web page.
 */
export class PdfFonts {
  private readonly glyphs: Glyph[] = [];
  private readonly places = new Map<string, number>();

  constructor(private readonly outline: GlyphReader) {}

  encode(label: CadLabel): FontRun[] {
    const runs: FontRun[] = [];
    for (const piece of pieces(label.t)) {
      const key = `${label.b ? 'b' : ''}\0${label.f ?? ''}\0${piece}`;
      let place = this.places.get(key);
      if (place === undefined) {
        place = this.glyphs.push({ text: piece, outline: this.outline(piece, label) }) - 1;
        this.places.set(key, place);
      }
      const font = Math.floor(place / CODES);
      const code = ((place % CODES) + 1).toString(16).padStart(2, '0');
      const last = runs[runs.length - 1];
      if (last?.font === font) last.codes += code;
      else runs.push({ font, codes: code });
    }
    return runs;
  }

  /** Write the fonts; the result is the entries of the page's font list. */
  async finish(file: PdfFile): Promise<string[]> {
    const entries: string[] = [];
    for (let first = 0; first < this.glyphs.length; first += CODES) {
      const id = await writeFont(file, this.glyphs.slice(first, first + CODES));
      entries.push(`/F${first / CODES} ${id} 0 R`);
    }
    return entries;
  }
}

async function writeFont(file: PdfFile, glyphs: Glyph[]): Promise<number> {
  const procedures: string[] = [];
  for (const [index, glyph] of glyphs.entries()) {
    const id = await file.addStream('', new Blob([drawing(glyph.outline)]));
    procedures.push(`/g${index + 1} ${id} 0 R`);
  }
  const names = glyphs.map((_, index) => `/g${index + 1}`).join(' ');
  const widths = glyphs.map((glyph) => Math.round(glyph.outline.advance)).join(' ');
  const unicode = await file.addStream('', new Blob([characterMap(glyphs)]));
  return file.add(
    '<< /Type /Font /Subtype /Type3 /FontBBox [0 0 0 0] /FontMatrix [0.001 0 0 0.001 0 0]' +
      ` /CharProcs << ${procedures.join(' ')} >>` +
      ` /Encoding << /Type /Encoding /Differences [1 ${names}] >>` +
      ` /FirstChar 1 /LastChar ${glyphs.length} /Widths [${widths}]` +
      ` /Resources << >> /ToUnicode ${unicode} 0 R >>`,
  );
}

/** Operators that fill an outline in the colour of the text. */
function drawing({ advance, loops }: GlyphOutline): string {
  let [left, bottom, right, top] = [0, 0, 0, 0];
  let path = '';
  for (const loop of loops) {
    for (let i = 0; i < loop.length; i += 2) {
      const x = Math.round(loop[i]);
      const y = Math.round(loop[i + 1]);
      left = Math.min(left, x);
      right = Math.max(right, x);
      bottom = Math.min(bottom, y);
      top = Math.max(top, y);
      path += `${x} ${y} ${i ? 'l' : 'm'}\n`;
    }
    path += 'h\n';
  }
  return `${Math.round(advance)} 0 ${left} ${bottom} ${right} ${top} d1\n${path}${path ? 'f\n' : ''}`;
}

/** What each code of a font means, for searching and copying. */
function characterMap(glyphs: Glyph[]): string {
  const lines = glyphs.map(
    // A code may stand for 256 code units at most.
    (glyph, index) => `<${(index + 1).toString(16).padStart(2, '0')}> <${utf16Hex(glyph.text.slice(0, 256))}>`,
  );
  const blocks: string[] = [];
  for (let i = 0; i < lines.length; i += 100) {
    const block = lines.slice(i, i + 100);
    blocks.push(`${block.length} beginbfchar\n${block.join('\n')}\nendbfchar`);
  }
  return `/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Adobe-Identity-UCS def
/CMapType 2 def
1 begincodespacerange
<00> <FF>
endcodespacerange
${blocks.join('\n')}
endcmap
CMapName currentdict /CMap defineresource pop
end
end
`;
}
