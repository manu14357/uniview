import { join, type FileBytes } from './fileBytes';
import { startsWith, viewOf } from './picture';

/** Compound files (OLE2), as far as it takes to read a few streams of a file on a server. */

const SIGNATURE = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const MINI_SECTOR = 64;
/** Streams shorter than this are in mini sectors. */
const MINI_LIMIT = 4096;
const HEADER_TABLES = 109;
const TABLES_AT_ONCE = 8;
/** Places this close to one another are read with all that is between them: a single read takes less time. */
const CLOSE = 512 * 1024;
const ENTRY = 128;
/** From here on a number is a mark and not a sector. */
const LAST_SECTOR = 0xfffffffa;
const STREAM = 2;
const STORAGE = 1;
/** A picture that is larger is none. */
const MOST = 32 * 1024 * 1024;
const MOST_DIRECTORY = 8 * 1024 * 1024;

export const isCompound = (head: Uint8Array) => startsWith(head, SIGNATURE);

interface Entry {
  start: number;
  size: number;
}

export class Compound {
  private readonly tables: number[] = [];
  private readonly links = new Map<number, DataView>();
  private readonly streams = new Map<string, Entry>();
  private miniLinks: DataView = new DataView(new ArrayBuffer(0));
  private root: Entry = { start: LAST_SECTOR, size: 0 };
  /** The sectors that hold the mini sectors. */
  private miniSectors: number[] | undefined;

  private constructor(
    private readonly file: FileBytes,
    private readonly sector: number,
  ) {}

  static async open(file: FileBytes): Promise<Compound | null> {
    const head = await file.read(0, 512);
    if (head.length < 512 || !isCompound(head)) return null;
    const view = viewOf(head);
    const power = view.getUint16(30, true);
    if (power !== 9 && power !== 12) return null;
    const compound = new Compound(file, 1 << power);
    const [folders, miniLinks] = [view.getUint32(48, true), view.getUint32(60, true)];
    await compound.readTables(view);
    // Each of these leads to the next. Read at the same time, they are there when their turn comes.
    const needed = [folders, miniLinks, ...compound.tables.slice(0, TABLES_AT_ONCE)].filter((sector) => sector < LAST_SECTOR);
    const [from, to] = [compound.offset(Math.min(...needed)), compound.offset(Math.max(...needed) + 1)];
    const ranges = to - from <= CLOSE ? [[from, to - from]] : needed.map((sector) => [compound.offset(sector), compound.sector]);
    for (const [start, length] of ranges) file.read(start, length).catch(() => undefined);
    const directory = await compound.join(await compound.chain(folders, MOST_DIRECTORY), MOST_DIRECTORY);
    compound.miniLinks = viewOf(await compound.join(await compound.chain(miniLinks, MOST), MOST));
    compound.readDirectory(directory);
    return compound;
  }

  /** A stream by its path, such as `images/preview`. */
  async stream(path: string): Promise<Uint8Array | null> {
    const entry = this.streams.get(path);
    if (!entry || !entry.size || entry.size > MOST) return null;
    if (entry.size >= MINI_LIMIT) return this.join(await this.chain(entry.start, entry.size), entry.size);
    this.miniSectors ??= await this.chain(this.root.start, this.root.size);
    const pieces: Promise<Uint8Array>[] = [];
    for (let at = entry.start, left = entry.size; left > 0 && at < LAST_SECTOR; left -= MINI_SECTOR) {
      const place = at * MINI_SECTOR;
      const sector = this.miniSectors[Math.floor(place / this.sector)];
      if (sector === undefined) return null;
      pieces.push(this.file.read(this.offset(sector) + (place % this.sector), Math.min(left, MINI_SECTOR)));
      at = at * 4 + 4 <= this.miniLinks.byteLength ? this.miniLinks.getUint32(at * 4, true) : LAST_SECTOR;
    }
    return join(await Promise.all(pieces));
  }

  private offset(sector: number): number {
    return (sector + 1) * this.sector;
  }

  private async readTables(header: DataView) {
    const add = (view: DataView, start: number, count: number) => {
      for (let i = 0; i < count; i++) {
        const sector = view.getUint32(start + i * 4, true);
        if (sector < LAST_SECTOR) this.tables.push(sector);
      }
    };
    add(header, 76, HEADER_TABLES);
    // More of them are in a chain of their own.
    const numbers = this.sector / 4 - 1;
    const most = this.file.size / this.sector;
    for (let next = header.getUint32(68, true); next < LAST_SECTOR && this.tables.length <= most; ) {
      const bytes = await this.file.read(this.offset(next), this.sector);
      if (bytes.length < this.sector) break;
      const view = viewOf(bytes);
      add(view, 0, numbers);
      next = view.getUint32(numbers * 4, true);
    }
  }

  /** The sectors from `start` on that hold `size` bytes. */
  private async chain(start: number, size: number): Promise<number[]> {
    const sectors: number[] = [];
    const numbers = this.sector / 4;
    const most = Math.min(size, this.file.size) / this.sector;
    for (let at = start; at < LAST_SECTOR && sectors.length < most; ) {
      sectors.push(at);
      const table = Math.floor(at / numbers);
      let links = this.links.get(table);
      if (!links) {
        if (this.tables[table] === undefined) break;
        links = viewOf(await this.file.read(this.offset(this.tables[table]), this.sector));
        this.links.set(table, links);
      }
      const place = (at % numbers) * 4;
      if (place + 4 > links.byteLength) break;
      at = links.getUint32(place, true);
    }
    return sectors;
  }

  private async join(sectors: number[], size: number): Promise<Uint8Array> {
    const pieces: Promise<Uint8Array>[] = [];
    for (let i = 0; i < sectors.length; ) {
      let end = i + 1;
      while (end < sectors.length && sectors[end] === sectors[end - 1] + 1) end++;
      pieces.push(this.file.read(this.offset(sectors[i]), (end - i) * this.sector));
      i = end;
    }
    return join(await Promise.all(pieces)).subarray(0, size);
  }

  private readDirectory(directory: Uint8Array) {
    const view = viewOf(directory);
    const utf16 = new TextDecoder('utf-16le');
    const waiting: [index: number, folder: string][] = [];
    const seen = new Set<number>();
    const add = (index: number, folder: string) => {
      if ((index + 1) * ENTRY > directory.length || seen.has(index)) return;
      seen.add(index);
      waiting.push([index, folder]);
    };
    add(0, '');
    for (let next = waiting.pop(); next; next = waiting.pop()) {
      const [index, folder] = next;
      const at = index * ENTRY;
      const number = (offset: number) => view.getUint32(at + offset, true);
      const length = Math.min(Math.max(view.getUint16(at + 64, true) - 2, 0), 64);
      const name = utf16.decode(directory.subarray(at, at + length));
      const kind = directory[at + 66];
      const entry = { start: number(116), size: number(120) };
      if (index === 0) this.root = entry;
      else {
        add(number(68), folder);
        add(number(72), folder);
        if (kind === STREAM) this.streams.set(folder + name, entry);
      }
      if (index === 0 || kind === STORAGE) add(number(76), index === 0 ? '' : `${folder}${name}/`);
    }
  }
}
