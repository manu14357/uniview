/**
 * Longest piece of a line laid out at once. A minified file can be one line of
 * many megabytes; it is shown as pieces that follow each other.
 */
export const MAX_ROW = 10_000;

interface Part {
  text: string;
  /** Number of its first row. */
  first: number;
  /** Where its rows start in `text`. */
  starts: Uint32Array;
}

/** Where to cut a line so that no character of two code units is torn apart. */
function cutAt(line: string, at: number): number {
  const code = line.charCodeAt(at);
  return code >= 0xdc00 && code <= 0xdfff ? at - 1 : at;
}

/**
 * Text cut into rows: its lines, very long ones in several rows. Only the
 * places where they start are kept. A string for each would need more memory
 * than the text itself, and a browser cannot hold that of a very large file.
 */
export class TextRows {
  count = 0;
  lineCount = 0;
  /** Characters in the longest row. */
  longest = 0;
  /** The line, from 0, that each row belongs to; null when every line is one row. */
  lineOf: Uint32Array | null = null;
  readonly parts: Part[] = [];
  /** Rows in which a line goes on. */
  private readonly later: number[] = [];
  /** Whether the last line has ended. */
  private isOver = true;
  /** The part that was used last. */
  private near = 0;

  static of(text: string): TextRows {
    const rows = new TextRows();
    rows.add(text);
    rows.finish();
    return rows;
  }

  /** The next part of the text, with lines that end in \n, \r\n or \r. */
  add(text: string): void {
    const { length } = text;
    let starts = new Uint32Array(Math.max(16, length >> 6));
    let used = 0;
    const start = (at: number, isLater: boolean) => {
      if (used === starts.length) {
        const more = new Uint32Array(used * 2);
        more.set(starts);
        starts = more;
      }
      if (isLater) this.later.push(this.count + used);
      starts[used++] = at;
    };
    let feed = text.indexOf('\n');
    let back = text.indexOf('\r');
    for (let at = 0; at < length; ) {
      if (feed >= 0 && feed < at) feed = text.indexOf('\n', at);
      if (back >= 0 && back < at) back = text.indexOf('\r', at);
      const end = feed < 0 ? (back < 0 ? length : back) : back < 0 ? feed : Math.min(feed, back);
      start(at, !this.isOver);
      while (end - at > MAX_ROW) {
        at = cutAt(text, at + MAX_ROW);
        start(at, true);
        this.longest = MAX_ROW;
      }
      this.longest = Math.max(this.longest, end - at);
      this.isOver = end < length;
      at = end === back && feed === end + 1 ? end + 2 : end + 1;
    }
    if (!used) return;
    this.parts.push({ text, first: this.count, starts: starts.slice(0, used) });
    this.count += used;
  }

  /** All parts are there. */
  finish(): void {
    if (this.isOver) this.parts.push({ text: '', first: this.count++, starts: new Uint32Array(1) });
    const { count, later } = this;
    this.lineCount = count - later.length;
    if (!later.length) return;
    const lineOf = new Uint32Array(count);
    for (let row = 1, next = later[0] === 0 ? 1 : 0; row < count; row++) {
      const isLater = later[next] === row;
      if (isLater) next++;
      lineOf[row] = lineOf[row - 1] + (isLater ? 0 : 1);
    }
    this.lineOf = lineOf;
  }

  /** The text of a row, without the end of its line. */
  row(index: number): string {
    const { parts } = this;
    while (index < parts[this.near].first) this.near--;
    while (index >= parts[this.near].first + parts[this.near].starts.length) this.near++;
    const { text, first, starts } = parts[this.near];
    const from = starts[index - first];
    let end = starts[index - first + 1] ?? text.length;
    if (end > from && text.charCodeAt(end - 1) === 10) end--;
    if (end > from && text.charCodeAt(end - 1) === 13) end--;
    return text.slice(from, end);
  }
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
export function findRows({ parts }: TextRows, pattern: RegExp | null, limit: number): number[] {
  if (!pattern) return [];
  const search = new RegExp(pattern.source, 'giu');
  const found: number[] = [];
  for (const { text, first, starts } of parts) {
    let row = 0;
    search.lastIndex = 0;
    // All of the text at once is many times faster than one row after the other.
    for (let match = search.exec(text); match; match = search.exec(text)) {
      if (found.length === limit) return found;
      let end = starts.length;
      while (end - row > 1) {
        const middle = (row + end) >> 1;
        if (starts[middle] <= match.index) row = middle;
        else end = middle;
      }
      found.push(first + row);
      if (++row === starts.length) break;
      search.lastIndex = starts[row];
    }
  }
  return found;
}

/** Where the matches in a row are, from and to, with the parts of those that the cuts of a long line go through. */
export function matchesIn(text: TextRows, row: number, pattern: RegExp): [from: number, to: number][] {
  const { lineOf } = text;
  const reach = pattern.source.length;
  const near = (other: number) => !!lineOf && lineOf[other] === lineOf[row];
  const before = near(row - 1) ? text.row(row - 1).slice(-reach) : '';
  const after = near(row + 1) ? text.row(row + 1).slice(0, reach) : '';
  const own = text.row(row);
  const { length } = own;
  const found: [number, number][] = [];
  for (const { index, 0: words } of (before + own + after).matchAll(pattern)) {
    const from = Math.max(0, index - before.length);
    const to = Math.min(length, index - before.length + words.length);
    if (from < to) found.push([from, to]);
  }
  return found;
}
