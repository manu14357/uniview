import type { Part, Source } from '../largeFile';

/** Compound files (OLE2), made anew with the streams that somebody needs, each in one piece. */

const HEADER = 512;
const HEADER_TABLES = 109;
const MINI_LIMIT = 4096;
const ENTRY = 128;
const LAST_SECTOR = 0xfffffffa;
const MORE_TABLES = 0xfffffffc;
const TABLE = 0xfffffffd;
const END = 0xfffffffe;
const FREE = 0xffffffff;
const STORAGE = 1;
const STREAM = 2;
const MOST_DIRECTORY = 64 * 1024 * 1024;

/** Sectors that follow each other in the file: the first, and the one after the last. */
type Run = [from: number, to: number];

const lengthOf = (runs: Run[]) => runs.reduce((sum, [from, to]) => sum + to - from, 0);

const viewOf = (data: Uint8Array) => new DataView(data.buffer, data.byteOffset, data.byteLength);

export async function compoundParts(file: Source, head: Uint8Array, needs: RegExp): Promise<Part[] | null> {
  const header = head.slice(0, HEADER);
  const view = viewOf(header);
  const power = view.getUint16(30, true);
  if (power !== 9 && power !== 12) return null;
  const sector = 1 << power;
  const numbers = sector / 4;
  /** Some programs leave the unused end of the last sector out of the file. */
  const placeOf = ([from, to]: Run): [start: number, end: number] => {
    const end = (to + 1) * sector;
    if (end - file.size >= sector) throw new RangeError('A stream leaves the file.');
    return [(from + 1) * sector, Math.min(end, file.size)];
  };
  const readRuns = (runs: Run[]) => file.read(runs.map(placeOf));

  const tables: number[] = [];
  const add = (from: DataView, start: number, count: number) => {
    for (let i = 0; i < count; i++) {
      const table = from.getUint32(start + i * 4, true);
      if (table < LAST_SECTOR) tables.push(table);
    }
  };
  add(view, 76, HEADER_TABLES);
  for (let next = view.getUint32(68, true), left = file.size / sector / numbers; next < LAST_SECTOR; left--) {
    if (left < 0) return null;
    const more = viewOf(await readRuns([[next, next + 1]]));
    add(more, 0, numbers - 1);
    next = more.getUint32(sector - 4, true);
  }
  const linkBytes = await readRuns(tables.map((table) => [table, table + 1]));
  if (linkBytes.length < tables.length * sector) return null;
  const links = new Uint32Array(linkBytes.buffer);

  /** Only in a damaged file do its streams have more sectors than there are. */
  let unused = links.length;
  /** The sectors from `start` on that hold `size` bytes, or all; fails if some are missing. */
  const chain = (start: number, size: number): Run[] => {
    const runs: Run[] = [];
    let left = Math.min(Math.ceil(size / sector), links.length);
    for (let at = start; left > 0 && at < LAST_SECTOR; left--) {
      const last = runs.at(-1);
      if (last?.[1] === at) last[1]++;
      else runs.push([at, at + 1]);
      if (at >= links.length || unused-- === 0) throw new RangeError('A stream leaves the file.');
      at = links[at];
    }
    if (left > 0 && size < Infinity) throw new RangeError('A stream is cut short.');
    return runs;
  };

  const folders = chain(view.getUint32(48, true), Infinity);
  if (lengthOf(folders) * sector > MOST_DIRECTORY) return null;
  const directory = (await readRuns(folders)).slice();
  const list = viewOf(directory);
  // Those of no path are needed too: a reader may find them by their name alone.
  const paths = pathsIn(directory, list);
  const chains: Run[][] = [folders, chain(view.getUint32(60, true), Infinity), chain(list.getUint32(116, true), Infinity)];
  const starts: [chain: number, entry: number][] = [[2, 0]];
  for (let at = ENTRY; at + ENTRY <= directory.length; at += ENTRY) {
    const size = list.getUint32(at + 120, true);
    if (directory[at + 66] !== STREAM || size < MINI_LIMIT) continue;
    const path = paths.get(at);
    if (path === undefined || needs.test(path)) {
      starts.push([chains.length, at]);
      chains.push(chain(list.getUint32(at + 116, true), size));
    } else {
      list.setUint32(at + 116, END, true);
      list.setUint32(at + 120, 0, true);
    }
  }

  const lengths = chains.map(lengthOf);
  const content = lengths.reduce((sum, length) => sum + length, 0);
  let tableCount = 0;
  let moreCount = 0;
  for (let before = -1; before < tableCount + moreCount; ) {
    before = tableCount + moreCount;
    tableCount = Math.ceil((content + before) / numbers);
    moreCount = Math.ceil(Math.max(tableCount - HEADER_TABLES, 0) / (numbers - 1));
  }
  const start = tableCount + moreCount;
  const newLinks = new Uint32Array(tableCount * numbers).fill(FREE);
  newLinks.fill(TABLE, 0, tableCount).fill(MORE_TABLES, tableCount, start);
  const firsts: number[] = [];
  let next = start;
  for (const length of lengths) {
    firsts.push(length ? next : END);
    for (const end = next + length; next < end; next++) newLinks[next] = next + 1 < end ? next + 1 : END;
  }
  const more = new Uint32Array(moreCount * numbers).fill(FREE);
  for (let i = HEADER_TABLES; i < tableCount; i++) more[i - HEADER_TABLES + Math.floor((i - HEADER_TABLES) / (numbers - 1))] = i;
  for (let i = 1; i <= moreCount; i++) more[i * numbers - 1] = i < moreCount ? tableCount + i : END;

  for (const [index, entry] of starts) list.setUint32(entry + 116, firsts[index], true);
  view.setUint32(44, tableCount, true);
  view.setUint32(48, firsts[0], true);
  view.setUint32(60, firsts[1], true);
  view.setUint32(68, moreCount ? tableCount : END, true);
  view.setUint32(72, moreCount, true);
  for (let i = 0; i < HEADER_TABLES; i++) view.setUint32(76 + i * 4, i < tableCount ? i : FREE, true);

  const parts: Part[] = [header, new Uint8Array(sector - HEADER), new Uint8Array(newLinks.buffer), new Uint8Array(more.buffer), directory];
  for (const run of chains.slice(1).flat()) {
    const [from, to] = placeOf(run);
    parts.push([from, to]);
    const missing = (run[1] + 1) * sector - to;
    if (missing) parts.push(new Uint8Array(missing));
  }
  return parts;
}

/** The path of each entry that the tree of folders leads to, by its place. */
function pathsIn(directory: Uint8Array, list: DataView): Map<number, string> {
  const paths = new Map<number, string>();
  const utf16 = new TextDecoder('utf-16le');
  const waiting: [entry: number, folder: string][] = [];
  const add = (index: number, folder: string) => {
    const at = index * ENTRY;
    if (at === 0 || at + ENTRY > directory.length || paths.has(at)) return;
    const length = Math.min(Math.max(list.getUint16(at + 64, true) - 2, 0), 64);
    paths.set(at, folder + utf16.decode(directory.subarray(at, at + length)));
    waiting.push([at, folder]);
  };
  add(list.getUint32(76, true), '');
  for (let next = waiting.pop(); next; next = waiting.pop()) {
    const [at, folder] = next;
    add(list.getUint32(at + 68, true), folder);
    add(list.getUint32(at + 72, true), folder);
    if (directory[at + 66] === STORAGE) add(list.getUint32(at + 76, true), `${paths.get(at)}/`);
  }
  return paths;
}
