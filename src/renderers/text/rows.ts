/**
 * Longest piece of a line laid out at once. A minified file can be one line of
 * many megabytes; it is shown as pieces that follow each other.
 */
export const MAX_ROW = 10_000;

/** Text cut into rows: its lines, very long ones in several rows. */
export interface TextRows {
  rows: string[];
  /** The line, from 0, that each row belongs to; null when every line is one row. */
  lineOf: Uint32Array | null;
  lineCount: number;
  /** Characters in the longest row. */
  longest: number;
}

/** Split text into lines, accepting \n, \r\n and \r endings. */
export function splitLines(text: string): string[] {
  // Splitting at a character is several times faster than at a pattern.
  return text.includes('\r') ? text.split(/\r\n?|\n/) : text.split('\n');
}

/** Where to cut a line so that no character of two code units is torn apart. */
function cutAt(line: string, at: number): number {
  const code = line.charCodeAt(at);
  return code >= 0xdc00 && code <= 0xdfff ? at - 1 : at;
}

/** Text, or the parts of a large one: a line may go on from one part to the next. */
export function splitRows(text: string | readonly string[]): TextRows {
  const parts = typeof text === 'string' ? [text] : text;
  if (parts.length === 1) {
    const lines = splitLines(parts[0]);
    const longest = lines.reduce((most, line) => Math.max(most, line.length), 0);
    if (longest <= MAX_ROW) return { rows: lines, lineOf: null, lineCount: lines.length, longest };
  }
  const rows: string[] = [];
  /** Rows in which a line goes on. */
  const later: number[] = [];
  let longest = 0;
  /** The last row so far, whose line may not be over. */
  let open = '';
  parts.forEach((part, number) => {
    // A line ending of two characters may be cut as well.
    const isCut = part.startsWith('\n') && !!parts[number - 1]?.endsWith('\r');
    const lines = splitLines(isCut ? part.slice(1) : part);
    lines[0] = open + lines[0];
    lines.forEach((line, i) => {
      let from = 0;
      while (line.length - from > MAX_ROW) {
        const to = cutAt(line, from + MAX_ROW);
        rows.push(line.slice(from, to));
        later.push(rows.length);
        from = to;
      }
      const rest = from ? line.slice(from) : line;
      if (i === lines.length - 1) open = rest;
      else rows.push(rest);
      longest = Math.max(longest, from ? MAX_ROW : rest.length);
    });
  });
  rows.push(open);
  const lineCount = rows.length - later.length;
  if (!later.length) return { rows, lineOf: null, lineCount, longest };
  const lineOf = new Uint32Array(rows.length);
  for (let row = 1, next = 0; row < rows.length; row++) {
    const goesOnHere = later[next] === row;
    if (goesOnHere) next++;
    lineOf[row] = lineOf[row - 1] + (goesOnHere ? 0 : 1);
  }
  return { rows, lineOf, lineCount, longest };
}

/** Line number to show before a row; empty before the later rows of a long line. */
export function rowLabel({ lineOf }: TextRows, row: number): string {
  if (!lineOf) return String(row + 1);
  return row > 0 && lineOf[row] === lineOf[row - 1] ? '' : String(lineOf[row] + 1);
}

/** Whether the line goes on in the next row. */
export function goesOn({ lineOf }: TextRows, row: number): boolean {
  return !!lineOf && lineOf[row] === lineOf[row + 1];
}

/** Finds typed text, whatever its case; null for nothing to find. */
export function searchPattern(query: string): RegExp | null {
  const words = query.trim();
  return words ? new RegExp(words.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&'), 'giu') : null;
}

/** The first rows in which a match starts, at most `limit`. Of a long line, it may end in the next row. */
export function findRows(rows: readonly string[], pattern: RegExp | null, limit: number, lineOf: TextRows['lineOf'] = null): number[] {
  if (!pattern) return [];
  // Without "g" a pattern does not remember where it was.
  const test = new RegExp(pattern.source, 'iu');
  const reach = pattern.source.length;
  const crosses = (i: number) => {
    if (lineOf?.[i] !== lineOf?.[i + 1]) return false;
    const end = rows[i].slice(-reach);
    const at = test.exec(end + rows[i + 1].slice(0, reach))?.index;
    return at !== undefined && at < end.length;
  };
  const found: number[] = [];
  for (let i = 0; i < rows.length && found.length < limit; i++) {
    if (test.test(rows[i]) || (lineOf && crosses(i))) found.push(i);
  }
  return found;
}

/** Where the matches in a row are, from and to, with the parts of those that the cuts of a long line go through. */
export function matchesIn({ rows, lineOf }: TextRows, row: number, pattern: RegExp): [from: number, to: number][] {
  const reach = pattern.source.length;
  const near = (other: number) => !!lineOf && lineOf[other] === lineOf[row];
  const before = near(row - 1) ? rows[row - 1].slice(-reach) : '';
  const after = near(row + 1) ? rows[row + 1].slice(0, reach) : '';
  const { length } = rows[row];
  const found: [number, number][] = [];
  for (const { index, 0: words } of (before + rows[row] + after).matchAll(pattern)) {
    const from = Math.max(0, index - before.length);
    const to = Math.min(length, index - before.length + words.length);
    if (from < to) found.push([from, to]);
  }
  return found;
}
