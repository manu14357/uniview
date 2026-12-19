/**
 * Write `rust/src/fonts.bin`: the advance widths and line heights of the fonts
 * Office documents use most. With them a document breaks its lines in the same
 * places on every computer, also where the font itself is missing, and the
 * engine rarely has to ask the browser for a width.
 *
 *   node src/renderers/office/text/make-font-table.mjs [font folder]
 *
 * Only numbers are taken from the font files, no outlines. Layout of the file,
 * little endian: u16 number of fonts; per font u8 name length, name (lower
 * case), u8 style (1 bold, 2 italic), u8 flags (1: has widths), u16 ascent,
 * u16 descent, u16 line gap (1/2048 em), then one u16 advance (1/2048 em,
 * 65535 = not in the font) per character of CHARACTERS when it has widths.
 */
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const folder = process.argv[2] ?? 'C:/Windows/Fonts';
const out = join(dirname(fileURLToPath(import.meta.url)), 'rust/src/fonts.bin');

/** Must equal `table_index` in fonts.rs. */
const CHARACTERS = [];
for (let c = 0x20; c <= 0x7e; c++) CHARACTERS.push(c);
for (let c = 0xa0; c <= 0x17f; c++) CHARACTERS.push(c);
for (let c = 0x2010; c <= 0x2026; c++) CHARACTERS.push(c);
CHARACTERS.push(0x2030, 0x2032, 0x2033, 0x2039, 0x203a, 0x20ac, 0x2122, 0x2212);

const WITH_WIDTHS = [
  ...['Calibri', 'Calibri Light', 'Cambria', 'Arial', 'Arial Narrow', 'Arial Black', 'Times New Roman'],
  ...['Courier New', 'Verdana', 'Tahoma', 'Georgia', 'Segoe UI', 'Trebuchet MS', 'Century Gothic'],
  ...['Garamond', 'Consolas', 'Candara', 'Corbel', 'Constantia', 'Franklin Gothic Book'],
  ...['Franklin Gothic Medium', 'Gill Sans MT', 'Book Antiqua', 'Palatino Linotype', 'Bookman Old Style'],
  ...['Comic Sans MS', 'Century Schoolbook', 'Century', 'Tw Cen MT', 'Rockwell', 'Impact', 'Lucida Sans Unicode'],
];
const LINE_HEIGHT_ONLY = [
  ...['Symbol', 'Wingdings', 'Webdings', 'Cambria Math', 'MS Gothic', 'MS PGothic', 'SimSun', 'NSimSun'],
  ...['Microsoft YaHei', 'Microsoft JhengHei', 'Yu Gothic', 'Malgun Gothic', 'PMingLiU-ExtB', 'Segoe UI Symbol'],
  ...['Segoe UI Emoji', 'Arial Unicode MS', 'Nirmala UI', 'Leelawadee UI', 'Ebrima', 'Sylfaen', 'Lucida Console'],
  ...['Agency FB', 'Bell MT', 'Berlin Sans FB', 'Bodoni MT', 'Brush Script MT', 'Californian FB', 'Calisto MT'],
  ...['Centaur', 'Copperplate Gothic Light', 'Copperplate Gothic Bold', 'Elephant', 'Eras Medium ITC'],
  ...['Footlight MT Light', 'Goudy Old Style', 'High Tower Text', 'Lucida Bright', 'Lucida Sans', 'Maiandra GD'],
  ...['Monotype Corsiva', 'Perpetua', 'Segoe Print', 'Segoe Script', 'Papyrus', 'Bahnschrift', 'Segoe UI Light'],
  ...['Segoe UI Semibold', 'Segoe UI Semilight', 'Franklin Gothic Demi', 'Lucida Fax', 'Ink Free', 'Gabriola'],
];

function* faces(file) {
  const b = readFileSync(join(folder, file));
  const at = b.toString('latin1', 0, 4) === 'ttcf' ? b.readUInt32BE(8) : 0;
  if (!at) yield face(b, 0);
  else for (let i = 0; i < at; i++) yield face(b, b.readUInt32BE(12 + 4 * i));
}

function face(b, at) {
  const tables = {};
  for (let i = 0, n = b.readUInt16BE(at + 4); i < n; i++) {
    const r = at + 12 + 16 * i;
    tables[b.toString('latin1', r, r + 4)] = b.readUInt32BE(r + 8);
  }
  if (!tables['OS/2'] || !tables.name || !tables.hhea || !tables.cmap) return null;
  const names = {};
  const name = tables.name;
  const strings = name + b.readUInt16BE(name + 4);
  for (let i = 0, n = b.readUInt16BE(name + 2); i < n; i++) {
    const r = name + 6 + 12 * i;
    const [platform, , language, id, length, offset] = [0, 2, 4, 6, 8, 10].map((o) => b.readUInt16BE(r + o));
    if (platform !== 3 || language !== 0x409 || id > 2) continue;
    names[id] = Buffer.from(b.subarray(strings + offset, strings + offset + length)).swap16().toString('utf16le');
  }
  return { b, tables, family: names[1], style: names[2] ?? '' };
}

function cmapOf({ b, tables }) {
  const at = tables.cmap;
  for (let i = 0, n = b.readUInt16BE(at + 2); i < n; i++) {
    const r = at + 4 + 8 * i;
    const sub = at + b.readUInt32BE(r + 4);
    if (b.readUInt16BE(r) !== 3 || b.readUInt16BE(sub) !== 4) continue;
    const segments = b.readUInt16BE(sub + 6) / 2;
    return (c) => {
      for (let s = 0; s < segments; s++) {
        if (b.readUInt16BE(sub + 14 + 2 * s) < c) continue;
        const start = b.readUInt16BE(sub + 16 + 2 * segments + 2 * s);
        if (start > c) return 0;
        const delta = b.readUInt16BE(sub + 16 + 4 * segments + 2 * s);
        const rangeAt = sub + 16 + 6 * segments + 2 * s;
        const range = b.readUInt16BE(rangeAt);
        if (!range) return (c + delta) & 0xffff;
        const glyph = b.readUInt16BE(rangeAt + range + 2 * (c - start));
        return glyph ? (glyph + delta) & 0xffff : 0;
      }
      return 0;
    };
  }
  return () => 0;
}

function measure(f, withWidths) {
  const { b, tables } = f;
  const em = b.readUInt16BE(tables.head + 18);
  const unit = (v) => Math.round((v * 2048) / em);
  const os2 = tables['OS/2'];
  let ascent = b.readUInt16BE(os2 + 74);
  let descent = b.readUInt16BE(os2 + 76);
  // The line gap as Windows computes it: what is left of hhea's line height.
  const [hAscent, hDescent, hGap] = [4, 6, 8].map((o) => b.readInt16BE(tables.hhea + o));
  let gap = Math.max(0, hGap - (ascent + descent - (hAscent - hDescent)));
  if (b.readUInt16BE(os2 + 62) & 0x80) {
    [ascent, descent, gap] = [68, 70, 72].map((o) => b.readInt16BE(os2 + o));
    descent = -descent;
  }
  const result = { ascent: unit(ascent), descent: unit(descent), gap: unit(gap) };
  if (withWidths) {
    const glyphOf = cmapOf(f);
    const metrics = b.readUInt16BE(tables.hhea + 34);
    result.widths = CHARACTERS.map((c) => {
      const glyph = glyphOf(c);
      return glyph ? unit(b.readUInt16BE(tables.hmtx + 4 * Math.min(glyph, metrics - 1))) : 0xffff;
    });
  }
  return result;
}

const found = new Map();
for (const file of readdirSync(folder)) {
  if (!/\.(ttf|ttc)$/i.test(file)) continue;
  for (const f of faces(file)) {
    if (!f?.family) continue;
    const style = (/bold/i.test(f.style) ? 1 : 0) | (/italic|oblique/i.test(f.style) ? 2 : 0);
    const key = `${f.family.toLowerCase()}|${style}`;
    if (!found.has(key)) found.set(key, f);
  }
}

const parts = [];
let count = 0;
for (const family of [...WITH_WIDTHS, ...LINE_HEIGHT_ONLY]) {
  const withWidths = WITH_WIDTHS.includes(family);
  let any = false;
  for (let style = 0; style < (withWidths ? 4 : 1); style++) {
    const f = found.get(`${family.toLowerCase()}|${style}`);
    if (!f) continue;
    any = true;
    count++;
    const m = measure(f, withWidths);
    const name = Buffer.from(family.toLowerCase());
    const numbers = Buffer.alloc(6 + (withWidths ? CHARACTERS.length * 2 : 0));
    [m.ascent, m.descent, m.gap, ...(m.widths ?? [])].forEach((v, i) => numbers.writeUInt16LE(v, i * 2));
    parts.push(Buffer.from([name.length]), name, Buffer.from([style, withWidths ? 1 : 0]), numbers);
    if (style === 0) console.log(family, m.ascent, m.descent, m.gap, ((m.ascent + m.descent + m.gap) / 2048).toFixed(3));
  }
  if (!any) console.log(`not on this computer: ${family}`);
}
const head = Buffer.alloc(2);
head.writeUInt16LE(count);
writeFileSync(out, Buffer.concat([head, ...parts]));
console.log(`${count} fonts, ${(Buffer.concat(parts).length / 1024).toFixed(0)} KB`);
