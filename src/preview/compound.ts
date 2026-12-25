import { join, type FileBytes } from './fileBytes';
import { startsWith, viewOf } from './picture';

/** Compound files (OLE2), as far as it takes to read a few streams of a file on a server. */

const SIGNATURE = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const MINI_SECTOR = 64;
/** Streams shorter than this are in mini sectors. */
const MINI_LIMIT = 4096;
const HEADER_TABLES = 109;
const SMALL_SECTOR = 512;
/** So many tables of a list are where a growing file gets them, or more: a few can have been moved. */
const MOST_NEAR = 0.75;
/** In sectors: a list can be a little off the place where it is looked for. */
const SPARE = 8;
const KB = 1024;
/** What belongs together was written together: so much before and after a place is read with it. */
const BEFORE = 32 * KB;
const AFTER = 96 * KB;
/** So much of a stream is asked for before it is known where all of it is. */
const MOST_AHEAD = 1024 * KB;
const ENTRY = 128;
/** From here on a number is a mark and not a sector. */
const LAST_SECTOR = 0xfffffffa;
const STREAM = 2;
const STORAGE = 1;
/** A picture that is larger is none. */
const MOST = 32 * 1024 * KB;
const MOST_DIRECTORY = 8 * 1024 * KB;

export const isCompound = (head: Uint8Array) => startsWith(head, SIGNATURE);

interface Entry {
  start: number;
  size: number;
}

const utf16 = new TextDecoder('utf-16le');

function nameOf(directory: Uint8Array, at: number): string {
  const length = Math.min(Math.max((directory[at + 64] | (directory[at + 65] << 8)) - 2, 0), 64);
  return utf16.decode(directory.subarray(at, at + length));
}

function entryOf(directory: Uint8Array, at: number): Entry {
  const view = viewOf(directory);
  return { start: view.getUint32(at + 116, true), size: view.getUint32(at + 120, true) };
}

/**
 * Large files have thousands of tables of links, whose places are in a chain
 * of lists all over the file, and each step along a chain can need one of the
 * tables. One request after the other, that takes seconds from a server. So
 * the directory is read only as far as needed, a list is looked for where
 * programs put it, and places are read together with what is around them.
 */
export class Compound {
  /** The sectors of the tables of links, as far as they are known. */
  private readonly tables: number[] = [];
  private readonly links = new Map<number, DataView>();
  /** The sectors of the lists of more tables than there are in the header, as far as they are known. */
  private readonly lists: number[] = [];
  private readonly directory: Uint8Array[] = [];
  private readonly folders: AsyncGenerator<number, void>;
  private readonly streams = new Map<string, Entry>();
  /** Entries that were named by another one, by the sector they are in, and what folder they belong to. */
  private readonly named = new Map<number, [index: number, folder: string][]>();
  private readonly seen = new Set<number>();
  private readonly miniStart: number;
  private miniLinks: DataView | undefined;
  /** The sectors that hold the mini sectors. */
  private miniSectors: number[] | undefined;

  private constructor(
    private readonly file: FileBytes,
    private readonly sector: number,
    header: DataView,
  ) {
    for (let i = 0; i < HEADER_TABLES; i++) this.tables.push(header.getUint32(76 + i * 4, true));
    this.lists[0] = header.getUint32(68, true);
    this.miniStart = header.getUint32(60, true);
    this.folders = this.chain(header.getUint32(48, true), MOST_DIRECTORY);
  }

  static async open(file: FileBytes): Promise<Compound | null> {
    const head = await file.read(0, 512);
    if (head.length < 512 || !isCompound(head)) return null;
    const view = viewOf(head);
    const power = view.getUint16(30, true);
    return power === 9 || power === 12 ? new Compound(file, 1 << power, view) : null;
  }

  /** A stream by its path, such as `images/preview`. The directory is read no further than to it. */
  async stream(path: string): Promise<Uint8Array | null> {
    while (!this.streams.has(path)) {
      if (this.directory.length > 0 && this.named.size === 0) return null; // all entries are known
      const { value: sector } = await this.folders.next();
      if (sector === undefined) return null;
      this.directory.push(await this.file.read(this.offset(sector), this.sector));
      this.readDirectory();
    }
    return this.content(this.streams.get(path)!);
  }

  /** Finds what the last sector of the directory leads to: an entry names others, which can be in later sectors. */
  private readDirectory() {
    const inEach = this.sector / ENTRY;
    const last = this.directory.length - 1;
    const waiting = this.named.get(last) ?? [];
    this.named.delete(last);
    const add = (index: number, folder: string) => {
      const sector = Math.floor(index / inEach);
      if (index >= LAST_SECTOR || this.seen.has(index)) return;
      this.seen.add(index);
      if (sector <= last) waiting.push([index, folder]);
      else if (this.named.has(sector)) this.named.get(sector)!.push([index, folder]);
      else this.named.set(sector, [[index, folder]]);
    };
    if (last === 0) add(0, '');
    for (let next = waiting.pop(); next; next = waiting.pop()) {
      const [index, folder] = next;
      const directory = this.directory[Math.floor(index / inEach)];
      const at = (index % inEach) * ENTRY;
      if (at + ENTRY > directory.length) continue;
      const view = viewOf(directory);
      const name = nameOf(directory, at);
      const kind = directory[at + 66];
      if (index !== 0) {
        add(view.getUint32(at + 68, true), folder);
        add(view.getUint32(at + 72, true), folder);
        if (kind === STREAM) this.streams.set(folder + name, entryOf(directory, at));
      }
      if (index === 0 || kind === STORAGE) add(view.getUint32(at + 76, true), index === 0 ? '' : `${folder}${name}/`);
    }
  }

  private async content({ start, size }: Entry): Promise<Uint8Array | null> {
    if (!size || size > MOST) return null;
    if (size >= MINI_LIMIT) return this.join(start, size, Math.min(size, MOST_AHEAD));
    if (!this.miniSectors) {
      const root = entryOf(this.directory[0], 0);
      const [links, sectors] = await Promise.all([this.join(this.miniStart, MOST), this.sectorsOf(root.start, root.size)]);
      this.miniLinks = viewOf(links);
      this.miniSectors = sectors;
    }
    const { miniLinks, miniSectors } = this;
    const pieces: Promise<Uint8Array>[] = [];
    for (let at = start, left = size; left > 0 && at < LAST_SECTOR; left -= MINI_SECTOR) {
      const place = at * MINI_SECTOR;
      const sector = miniSectors[Math.floor(place / this.sector)];
      if (sector === undefined) return null;
      pieces.push(this.file.read(this.offset(sector) + (place % this.sector), Math.min(left, MINI_SECTOR)));
      at = at * 4 + 4 <= miniLinks!.byteLength ? miniLinks!.getUint32(at * 4, true) : LAST_SECTOR;
    }
    return join(await Promise.all(pieces));
  }

  private offset(sector: number): number {
    return (sector + 1) * this.sector;
  }

  /** The sector of a table. */
  private async placeOf(table: number): Promise<number> {
    if (this.tables[table] !== undefined) return this.tables[table];
    const list = Math.floor((table - HEADER_TABLES) / (this.sector / 4 - 1));
    if (this.lists[list] === undefined && (await this.findList(list))) return this.tables[table];
    // Each list says where the next one is, and the one before this can be where it is looked for.
    if (this.lists[list] === undefined) await this.findList(list - 1);
    let next = list;
    while (next > 0 && this.lists[next] === undefined) next--;
    for (; next <= list && this.lists[next] < LAST_SECTOR; next++) {
      const bytes = await this.file.read(this.offset(this.lists[next]), this.sector);
      if (bytes.length < this.sector) break;
      this.keepList(next, viewOf(bytes));
    }
    return this.tables[table] ?? LAST_SECTOR;
  }

  /** Keeps the places in a list. */
  private keepList(list: number, view: DataView) {
    const count = this.sector / 4 - 1;
    for (let i = 0; i < count; i++) this.tables[HEADER_TABLES + list * count + i] = view.getUint32(i * 4, true);
    this.lists[list + 1] = view.getUint32(count * 4, true);
  }

  /**
   * Looks for a list without those before it. A growing file gets each of its
   * tables, and each list, when the sectors before it are used up: they lie
   * at even distances, a little in front of the first sector they are about.
   */
  private async findList(list: number): Promise<boolean> {
    if (list < 1 || this.sector !== SMALL_SECTOR) return false; // with larger ones, few files have a second list
    const links = this.sector / 4;
    const count = links - 1;
    const first = HEADER_TABLES + list * count;
    const isNear = (sector: number, table: number) => sector > (table - 2) * links && sector < (table + 1) * links;
    // The tables in the header show how far in front.
    let most = 0;
    for (let i = 1; i < HEADER_TABLES; i++) most = Math.max(most, i * links - this.tables[i]);
    const before = Math.min(most, 2 * links) + SPARE;
    const area = await this.file.read(this.offset(first * links - before), (before + SPARE) * this.sector);
    for (let at = 0; at + this.sector <= area.length; at += this.sector) {
      const view = new DataView(area.buffer, area.byteOffset + at, this.sector);
      if (!isNear(view.getUint32(0, true), first)) continue;
      let near = 0;
      let used = 0;
      for (let i = 0; i < count; i++) {
        const sector = view.getUint32(i * 4, true);
        if (sector >= LAST_SECTOR) continue;
        used++;
        if (isNear(sector, first + i)) near++;
      }
      if (near < used * MOST_NEAR) continue;
      this.keepList(list, view);
      return true;
    }
    return false;
  }

  private async linksIn(table: number): Promise<DataView | null> {
    let links = this.links.get(table);
    if (links) return links;
    const sector = await this.placeOf(table);
    if (sector >= LAST_SECTOR) return null;
    links = viewOf(await this.file.read(this.offset(sector), this.sector));
    this.links.set(table, links);
    return links;
  }

  /** The sectors from `start` on that hold `size` bytes, of which the first `ahead` are needed too. */
  private async *chain(start: number, size: number, ahead = 0): AsyncGenerator<number, void> {
    const numbers = this.sector / 4;
    const most = Math.min(size, this.file.size) / this.sector;
    for (let at = start, count = 0; at < LAST_SECTOR && count < most; count++) {
      const place = this.offset(at);
      if (place >= this.file.size) return; // damaged
      const table = Math.floor(at / numbers);
      if (!this.file.has(place)) {
        this.file.expect(place - BEFORE, BEFORE + Math.max(ahead - count * this.sector, ahead ? this.sector : AFTER));
        this.linksIn(table).catch(() => undefined); // at the same time
      }
      yield at;
      const links = await this.linksIn(table);
      const link = (at % numbers) * 4;
      if (!links || link + 4 > links.byteLength) return;
      at = links.getUint32(link, true);
    }
  }

  private async sectorsOf(start: number, size: number, ahead = 0): Promise<number[]> {
    const sectors: number[] = [];
    for await (const sector of this.chain(start, size, ahead)) sectors.push(sector);
    return sectors;
  }

  private async join(start: number, size: number, ahead = 0): Promise<Uint8Array> {
    const sectors = await this.sectorsOf(start, size, ahead);
    const pieces: Promise<Uint8Array>[] = [];
    // Pieces with little between them come in one request.
    const [from, to] = [sectors[0], sectors[sectors.length - 1]];
    if (to + 1 - from <= sectors.length + BEFORE / this.sector) await this.file.read(this.offset(from), (to + 1 - from) * this.sector);
    for (let i = 0; i < sectors.length; ) {
      let end = i + 1;
      while (end < sectors.length && sectors[end] === sectors[end - 1] + 1) end++;
      pieces.push(this.file.read(this.offset(sectors[i]), (end - i) * this.sector));
      i = end;
    }
    return join(await Promise.all(pieces)).subarray(0, size);
  }
}
