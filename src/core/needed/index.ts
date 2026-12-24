import { largeBlob, MOST_BYTES, sizeOf, TooLargeError, type LargeFile, type OnProgress, type Part, type Piece, type Source } from '../largeFile';
import { archiveParts } from './archive';
import { compoundParts } from './compound';
import { glbParts } from './glb';
import { jtParts, nxParts } from './lists';

/** Leaving out less than this part of a file is not worth the time to find it. */
const WORTH = 0.05;

type Find = (file: Source, head: Uint8Array, needs: RegExp) => Promise<Part[] | null>;

const ascii = (text: string) => Array.from(text, (letter) => letter.charCodeAt(0));
const startsWith = (data: Uint8Array, start: number[]) => start.every((byte, i) => data[i] === byte);

/** Containers without names: what is needed of them is the same for everyone. */
const UNNAMED: [start: number[], find: Find][] = [
  [ascii('glTF'), glbParts],
  [ascii('Version '), jtParts],
];
const SMALL_SECTORS = 9;
/**
 * With small sectors, the table that says where everything is lies spread over
 * the whole file. To read it takes as long as to read the file, and is only
 * worth it where there is no other way.
 */
const compound: Find = async (file, head, needs) =>
  head[30] === SMALL_SECTORS && file.size <= MOST_BYTES ? null : compoundParts(file, head, needs);

const NAMED: [start: number[], find: Find][] = [
  [[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1], compound],
  [ascii('SPLMSSTR'), nxParts],
  [[], archiveParts], // its reader finds out: the files of SolidWorks have no fixed start
];

const finderFor = (head: Uint8Array, needs?: RegExp) => [...UNNAMED, ...(needs ? NAMED : [])].find(([start]) => startsWith(head, start))?.[1];

/**
 * The parts of a file that make a smaller one of the same kind, with only what
 * its reader uses: the streams or files in it whose names `needs` matches.
 * `null` when all of it is needed, or it is not known how it is laid out.
 */
export async function neededParts(file: LargeFile, needs?: RegExp): Promise<Part[] | null> {
  const { size, take } = file;
  const head = new Uint8Array(file.head);
  const find = finderFor(head, needs);
  if (!find || !take) return null;
  const read: Source['read'] = async (parts) => new Uint8Array(await take(parts));
  const parts = await find({ size, read }, head, needs!).catch((error: unknown) => {
    file.signal?.throwIfAborted();
    if (error instanceof DOMException) throw error; // the file cannot be read any more
    return null; // damaged, or a server that sends no parts: the reader gets the whole file, and says what is wrong
  });
  const isInside = (part: Part) => part instanceof Uint8Array || (part[0] >= 0 && part[0] <= part[1] && part[1] <= size);
  return parts?.every(isInside) && sizeOf(parts) < size * (1 - WORTH) ? parts : null;
}

/** What the reader of a file needs of it, in one block. A file on the computer of which all is needed is given as it is. */
export async function neededBlock(file: LargeFile, needs?: RegExp, onProgress?: OnProgress): Promise<Piece> {
  let from = file;
  let parts = await neededParts(from, needs);
  if (!parts && file.size > MOST_BYTES && !file.blob && finderFor(new Uint8Array(file.head), needs)) {
    // The browser can keep a download of any size, and give parts of it.
    from = await largeBlob(await file.toBlob(), file.signal ?? new AbortController().signal);
    parts = await neededParts(from, needs);
  }
  const size = parts ? sizeOf(parts) : file.size;
  if (size > MOST_BYTES) throw new TooLargeError(file.size, parts ? size : undefined);
  return parts ? from.take!(parts, onProgress) : (from.blob ?? from.whole(onProgress));
}
