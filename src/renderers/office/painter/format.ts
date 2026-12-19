/**
 * The display list as Rust writes it; `office/drawing/rust/src/list.rs`
 * explains every word of it.
 */

export interface DisplayList {
  words: Uint32Array;
  text: string;
}

export const VERSION = 0x55564c01;

/** Commands, the low 8 bits of their first word; the others are its length. */
export const Op = {
  Save: 1,
  Restore: 2,
  Transform: 3,
  Path: 4,
  Clip: 5,
  Fill: 6,
  Stroke: 7,
  FillRect: 8,
  Line: 9,
  Image: 10,
  Text: 11,
  StrokeText: 12,
  Layer: 13,
  EndLayer: 14,
  Link: 15,
  Break: 16,
} as const;

/** a b c d e f, as a canvas takes them. */
export type Matrix = readonly [number, number, number, number, number, number];

/** What has to be decoded before a list is painted. */
export interface PictureNeed {
  picture: number;
  /** Largest size it is painted at, in CSS pixels at 100 %. */
  width: number;
  height: number;
}

export function isDisplayList(list: DisplayList): boolean {
  return list.words.length >= 8 && list.words[0] === VERSION;
}

/** The same memory as numbers with fractions. */
export function floatsOf(words: Uint32Array): Float32Array {
  return new Float32Array(words.buffer, words.byteOffset, words.length);
}

export function multiply(m: Matrix, n: Matrix): Matrix {
  return [
    m[0] * n[0] + m[2] * n[1],
    m[1] * n[0] + m[3] * n[1],
    m[0] * n[2] + m[2] * n[3],
    m[1] * n[2] + m[3] * n[3],
    m[0] * n[4] + m[2] * n[5] + m[4],
    m[1] * n[4] + m[3] * n[5] + m[5],
  ];
}

export function matrixAt(floats: Float32Array, at: number): Matrix {
  return [
    floats[at],
    floats[at + 1],
    floats[at + 2],
    floats[at + 3],
    floats[at + 4],
    floats[at + 5],
  ];
}

export function picturesOf({ words }: DisplayList): PictureNeed[] {
  const floats = floatsOf(words);
  const needs: PictureNeed[] = [];
  for (let i = 0, at = words[5]; i < words[6]; i++, at += 4) {
    needs.push({ picture: words[at], width: floats[at + 1], height: floats[at + 2] });
  }
  return needs;
}

/** CSS's own families, which must not be quoted. */
const GENERIC = /^(serif|sans-serif|monospace|cursive|fantasy|system-ui|math|emoji)$/;

/** Names come from files, so only plain characters get into the CSS. */
function quoted(family: string): string {
  const name = family.trim();
  if (GENERIC.test(name)) return name;
  const safe = name.replace(/["\\\n\r\f;{}]/g, '');
  return safe && `"${safe}"`;
}

export interface FontEntry {
  /** In front of the size: `italic 700 `. */
  style: string;
  /** Behind the size: ` "Calibri", sans-serif`. */
  families: string;
}

export function fontsOf({ words, text }: DisplayList): FontEntry[] {
  const fonts: FontEntry[] = [];
  for (let i = 0, at = words[3]; i < words[4]; i++, at += 4) {
    const families = text
      .slice(words[at], words[at] + words[at + 1])
      .split(',')
      .map(quoted)
      .filter(Boolean);
    fonts.push({
      style: `${words[at + 3] ? 'italic ' : ''}${words[at + 2]} `,
      families: families.join(', ') || 'sans-serif',
    });
  }
  return fonts;
}
