import type { Entry } from '../entry';
import { urlOf } from '../api';

/** So much of a file is read. */
export const MOST_READ = 2 * 1024 * 1024;
/** A page cannot be higher than so many lines. */
const MOST_LINES = 1_000_000;
/** Of one line: programs write all of their data into a single one. */
export const LONGEST = 10_000;
/** In the beginning of a file, one in so many bytes can be one that no text has. */
const ODD_SHARE = 50;

const isOdd = (byte: number) => byte < 32 && byte !== 27 && (byte < 8 || byte > 13);

/** What the bytes say, or `null` when they are no text. `isCut`: the last letter may be missing its end. */
export function decode(bytes: Uint8Array, isCut = false): string | null {
  const marked = bytes[0] === 0xff && bytes[1] === 0xfe ? 'utf-16le' : bytes[0] === 0xfe && bytes[1] === 0xff ? 'utf-16be' : null;
  if (marked) return new TextDecoder(marked).decode(bytes, { stream: isCut });
  const start = bytes.subarray(0, 8192);
  // No text has a zero in it. Anything else that is odd can be there by accident, or to steer a machine.
  if (bytes.includes(0) || start.reduce((sum, byte) => sum + Number(isOdd(byte)), 0) * ODD_SHARE > start.length) return null;
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes, { stream: isCut });
  } catch {
    return new TextDecoder('windows-1252').decode(bytes);
  }
}

export interface TextOf {
  lines: string[];
  /** There is more in the file than was read. */
  isCut: boolean;
}

/** The lines of a text, without the empty one that a last line break leaves. */
export function linesOf(text: string): string[] {
  const lines = text.split(/\r\n|\r|\n/);
  if (lines.length > 1 && lines.at(-1) === '') lines.pop();
  return lines;
}

/** The beginning of a file as text. `null` when it is none. */
export async function readText(entry: Entry, signal: AbortSignal, most = MOST_READ): Promise<TextOf | null> {
  const response = await fetch(urlOf(entry), { headers: { Range: `bytes=0-${most - 1}` }, signal });
  // There is no first byte in an empty file.
  if (response.status === 416) return { lines: [''], isCut: false };
  if (!response.ok) throw new Error(response.status === 404 ? 'The file is not there any more.' : 'The file could not be read.');
  const bytes = new Uint8Array(await response.arrayBuffer());
  const all = Number(/\/(\d+)$/.exec(response.headers.get('content-range') ?? '')?.[1] ?? bytes.length);
  const isCut = all > bytes.length;
  const text = decode(bytes, isCut);
  if (text === null) return null;
  const lines = linesOf(text);
  return lines.length > MOST_LINES ? { lines: lines.slice(0, MOST_LINES), isCut: true } : { lines, isCut };
}

/** A place in the text: the line, and the letter in it. */
export interface Spot {
  line: number;
  at: number;
}

export const isBefore = (a: Spot, b: Spot) => a.line < b.line || (a.line === b.line && a.at < b.at);

/** All between two places, also of the lines that are not on the screen. */
export function textBetween(lines: readonly string[], from: Spot, to: Spot): string {
  if (from.line === to.line) return lines[from.line].slice(from.at, to.at);
  return [lines[from.line].slice(from.at), ...lines.slice(from.line + 1, to.line), lines[to.line].slice(0, to.at)].join('\n');
}

export const TAB = 4;
const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff00-\uff60\uffe0-\uffe6]/;
/** Letters that are all of the same width. */
const EVEN = /^[\x20-\x7e]*$/;

/** Where a line goes on in the next row when `columns` letters fit beside each other. The first is always 0. */
export function breaksOf(line: string, columns: number): number[] {
  const breaks = [0];
  if (EVEN.test(line)) {
    for (let at = columns; at < line.length; at += columns) breaks.push(at);
    return breaks;
  }
  let column = 0;
  let at = 0;
  for (const letter of line) {
    const width = letter === '\t' ? TAB - (column % TAB) : WIDE.test(letter) ? 2 : 1;
    if (column > 0 && column + width > columns) {
      breaks.push(at);
      column = 0;
    }
    column += letter === '\t' ? TAB - (column % TAB) : width;
    at += letter.length;
  }
  return breaks;
}

/** How many columns the widest line takes. */
export function widestOf(lines: readonly string[]): number {
  let widest = 0;
  for (const line of lines) {
    let width = Math.min(line.length, LONGEST);
    // Each tab is at most so wide.
    for (let at = line.indexOf('\t'); at >= 0 && at < LONGEST; at = line.indexOf('\t', at + 1)) width += TAB - 1;
    if (WIDE.test(line)) width *= 2;
    if (width > widest) widest = width;
  }
  return widest;
}

export interface Found {
  line: number;
  from: number;
  to: number;
}

/** Where some words are, in large or small letters. Not more than `most`. */
export function findIn(lines: readonly string[], words: string, most = 10_000): Found[] {
  const found: Found[] = [];
  const wanted = words.toLowerCase();
  if (!wanted) return found;
  for (let line = 0; line < lines.length; line++) {
    const shown = lines[line].slice(0, LONGEST).toLowerCase();
    for (let at = shown.indexOf(wanted); at >= 0; at = shown.indexOf(wanted, at + wanted.length)) {
      found.push({ line, from: at, to: at + wanted.length });
      if (found.length >= most) return found;
    }
  }
  return found;
}
