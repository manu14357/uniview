/** Files from this size on are read in pieces where that is possible. */
export const LARGE = 64 * 1024 * 1024;
/** Bytes of each piece but the last. */
export const PIECE = 32 * 1024 * 1024;
/** So much of a large file tells its format. */
export const HEAD = 64 * 1024;
/** Pieces read at a time: a browser takes several from a disk sooner than one after the other. */
const AHEAD = 4;
/** The most that a browser, WebAssembly, and a message to a worker can take in one block. */
export const MOST_BYTES = 2 ** 31 - 1;

const gigabytes = (size: number) => `${(size / 1e9).toFixed(1)} GB`;

/** For files whose reader needs more in one block than a browser can give, all of it or the `needed` bytes. */
export class TooLargeError extends Error {
  constructor(size: number, needed?: number) {
    const has = `This file has ${gigabytes(size)}`;
    super(
      needed
        ? `${has}, and ${gigabytes(needed)} of them are needed to show it. A browser can take up to 2.1 GB.`
        : `${has}. In a browser, files of its kind can have up to 2.1 GB.`,
    );
    this.name = 'TooLargeError';
  }
}

export type OnProgress = (fraction: number) => void;
/** A piece that is in memory, or one that is still in its file. */
export type Piece = ArrayBuffer | Blob;

/** Bytes made anew, or those of a file from one place to another. */
export type Part = Uint8Array<ArrayBuffer> | readonly [start: number, end: number];
/** Puts parts of a file, or of its bytes, together to one block. */
export type Take = (parts: readonly Part[], onProgress?: OnProgress) => Promise<ArrayBuffer>;

/** What tells which parts of a file are needed. */
export interface Source {
  readonly size: number;
  read(parts: readonly Part[]): Promise<Uint8Array<ArrayBuffer>>;
}

export const sizeOf = (parts: readonly Part[]) =>
  parts.reduce((sum, part) => sum + (part instanceof Uint8Array ? part.byteLength : part[1] - part[0]), 0);

/**
 * A file that is better not held in memory as a whole. Browsers do not pass
 * on more than 2 GB at once, and a copy of so much takes long.
 */
export class LargeFile {
  constructor(
    /** Of a packed download only an estimate until all of it is there. */
    public size: number,
    /** The first {@link HEAD} bytes. */
    readonly head: ArrayBuffer,
    private readonly read: () => AsyncIterable<Piece>,
    /** The file itself, if the page has it. */
    readonly blob?: Blob,
    /** Aborted when nobody wants the file any more. */
    readonly signal?: AbortSignal,
    /** Missing if the file can only be read from its start on. */
    readonly take?: Take,
  ) {}

  /** All of the file, in order. Each call reads it anew. */
  async *pieces(): AsyncGenerator<Piece, void> {
    let size = 0;
    for await (const piece of this.read()) {
      size += piece instanceof Blob ? piece.size : piece.byteLength;
      yield piece;
    }
    this.size = size;
  }

  /** The content of all pieces, the next ones being read while one is used. */
  async *buffers(): AsyncGenerator<ArrayBuffer, void> {
    const reading: Promise<ArrayBuffer>[] = [];
    for await (const piece of this.pieces()) {
      const bytes = piece instanceof Blob ? piece.arrayBuffer() : Promise.resolve(piece);
      bytes.catch(() => undefined); // reported when it is its turn
      reading.push(bytes);
      if (reading.length === AHEAD) yield await reading.shift()!;
    }
    for (const bytes of reading) yield await bytes;
  }

  /** The file in one block, for readers that need it so. */
  async whole(onProgress?: OnProgress): Promise<ArrayBuffer> {
    const { blob } = this;
    if (blob) {
      const all = new Uint8Array(blob.size);
      let next = 0;
      let done = 0;
      const readOn = async () => {
        while (next < blob.size) {
          this.signal?.throwIfAborted();
          const at = next;
          next += PIECE;
          const bytes = new Uint8Array(await blob.slice(at, next).arrayBuffer());
          all.set(bytes, at);
          onProgress?.((done += bytes.length) / blob.size);
        }
      };
      await Promise.all(Array.from({ length: AHEAD }, readOn));
      return all.buffer;
    }
    const pieces: ArrayBuffer[] = [];
    let size = 0;
    for await (const piece of this.pieces()) {
      const bytes = piece instanceof Blob ? await piece.arrayBuffer() : piece;
      pieces.push(bytes);
      size += bytes.byteLength;
      onProgress?.(Math.min(size / this.size, 1));
    }
    const out = new Uint8Array(size);
    let at = 0;
    for (const piece of pieces) {
      out.set(new Uint8Array(piece), at);
      at += piece.byteLength;
    }
    return out.buffer;
  }

  /** The file for saving, or for passing it on whatever its size. */
  async toBlob(onProgress?: OnProgress): Promise<Blob> {
    if (this.blob) return this.blob;
    const pieces: Piece[] = [];
    // The browser keeps blobs outside of the page's memory.
    let size = 0;
    for await (const piece of this.pieces()) {
      const blob = piece instanceof Blob ? piece : new Blob([piece]);
      pieces.push(blob);
      size += blob.size;
      onProgress?.(Math.min(size / this.size, 1));
    }
    return new Blob(pieces);
  }
}

/** How parts of a file are read. */
interface Reads {
  /** Parts this close to one another are read together with what is between them. */
  close: number;
  atOnce: number;
  /** With more reads than this it fails. */
  most: number;
}
const LONGEST_READ = 16 * 1024 * 1024;
/** For a file on a disk: a read takes about as long as half a megabyte more. */
const READS: Reads = { close: 512 * 1024, atOnce: AHEAD, most: Infinity };

/** Takes parts of a file with as few calls of `read` as make sense. */
export function takeParts(read: (from: number, to: number) => Promise<ArrayBuffer | Uint8Array>, { close, atOnce, most }: Reads): Take {
  return async (parts, onProgress) => {
    const out = new Uint8Array(sizeOf(parts));
    const reads: { from: number; to: number; copies: [from: number, to: number, at: number][] }[] = [];
    let at = 0;
    let wanted = 0;
    for (const part of parts) {
      if (part instanceof Uint8Array) {
        out.set(part, at);
        at += part.byteLength;
        continue;
      }
      for (let from = part[0]; from < part[1]; ) {
        let last = reads.at(-1);
        if (!last || from < last.to || from - last.to > close || from - last.from >= LONGEST_READ) {
          last = { from, to: from, copies: [] };
          reads.push(last);
        }
        last.to = Math.min(part[1], last.from + LONGEST_READ);
        last.copies.push([from, last.to, at]);
        at += last.to - from;
        wanted += last.to - from;
        from = last.to;
      }
    }
    if (reads.length > most) throw new Error('The parts of the file are too scattered.');
    let next = 0;
    let done = 0;
    const readOn = async () => {
      while (next < reads.length) {
        const { from, to, copies } = reads[next++];
        const bytes = new Uint8Array(await read(from, to));
        for (const [start, end, place] of copies) {
          out.set(bytes.subarray(start - from, end - from), place);
          done += end - start;
        }
        onProgress?.(done / wanted);
      }
    };
    await Promise.all(Array.from({ length: Math.min(atOnce, reads.length) }, readOn));
    return out.buffer;
  };
}

/** A file on the computer. Its pieces are read by whoever gets them. */
export async function largeBlob(blob: Blob, signal: AbortSignal): Promise<LargeFile> {
  return new LargeFile(
    blob.size,
    await blob.slice(0, HEAD).arrayBuffer(),
    async function* () {
      for (let at = 0; at < blob.size; at += PIECE) {
        signal.throwIfAborted();
        yield blob.slice(at, at + PIECE);
      }
    },
    blob,
    signal,
    takeParts((from, to) => {
      signal.throwIfAborted();
      return blob.slice(from, to).arrayBuffer();
    }, READS),
  );
}

/** Bytes that the host has in memory. They are copied one piece at a time. */
export function largeBytes(bytes: Uint8Array, signal: AbortSignal): LargeFile {
  const pieces = async function* () {
    for (let at = 0; at < bytes.byteLength; at += PIECE) {
      signal.throwIfAborted();
      yield bytes.slice(at, at + PIECE).buffer as ArrayBuffer;
    }
  };
  const take = takeParts(async (from, to) => bytes.subarray(from, to), READS);
  return new LargeFile(bytes.byteLength, bytes.slice(0, HEAD).buffer as ArrayBuffer, pieces, undefined, signal, take);
}

/** What comes from `reader`, after `first`, in pieces of the usual size. */
export async function* piecesOf(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  first: readonly Uint8Array[] = [],
): AsyncGenerator<ArrayBuffer, void> {
  let isDone = false;
  try {
    let piece = new Uint8Array(PIECE);
    let filled = 0;
    const waiting = [...first];
    for (;;) {
      let chunk = waiting.shift();
      if (!chunk) {
        const next = await reader.read();
        if (next.done) break;
        chunk = next.value;
      }
      for (let at = 0; at < chunk.byteLength; ) {
        const part = chunk.subarray(at, at + PIECE - filled);
        piece.set(part, filled);
        filled += part.byteLength;
        at += part.byteLength;
        if (filled < PIECE) continue;
        yield piece.buffer;
        piece = new Uint8Array(PIECE);
        filled = 0;
      }
    }
    isDone = true;
    if (filled > 0) yield piece.buffer.slice(0, filled);
  } finally {
    if (!isDone) reader.cancel().catch(() => undefined);
  }
}
