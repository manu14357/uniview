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

/** For kinds of files whose reader needs all of it in one block. */
export class TooLargeError extends Error {
  constructor(size: number) {
    super(`This file has ${(size / 1e9).toFixed(1)} GB. In a browser, files of its kind can have up to 2.1 GB.`);
    this.name = 'TooLargeError';
  }
}

export type OnProgress = (fraction: number) => void;
/** A piece that is in memory, or one that is still in its file. */
export type Piece = ArrayBuffer | Blob;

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
    private readonly signal?: AbortSignal,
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
  async toBlob(): Promise<Blob> {
    if (this.blob) return this.blob;
    const pieces: Piece[] = [];
    // The browser keeps blobs outside of the page's memory.
    for await (const piece of this.pieces()) pieces.push(piece instanceof Blob ? piece : new Blob([piece]));
    return new Blob(pieces);
  }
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
  );
}

/** Bytes that the host has in memory. They are copied one piece at a time. */
export function largeBytes(bytes: Uint8Array, signal: AbortSignal): LargeFile {
  return new LargeFile(bytes.byteLength, bytes.slice(0, HEAD).buffer as ArrayBuffer, async function* () {
    for (let at = 0; at < bytes.byteLength; at += PIECE) {
      signal.throwIfAborted();
      yield bytes.slice(at, at + PIECE).buffer as ArrayBuffer;
    }
  });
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
