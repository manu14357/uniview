import { FetchError, nameFromDisposition, nameFromUrl } from '../core/loadSource';
import type { FileSource } from '../core/types';

/** A file of which only the parts are read that somebody asks for. */
export interface FileBytes {
  readonly size: number;
  /** Fewer bytes than asked for at the end of the file. */
  read(start: number, length: number): Promise<Uint8Array>;
}

export interface OpenedFile {
  bytes: FileBytes;
  name: string;
  mime: string | null;
}

/** Parts are read in blocks of this size, which are kept: what belongs together often lies together. */
const BLOCK = 64 * 1024;

export function inMemory(data: Uint8Array): FileBytes {
  return { size: data.length, read: async (start, length) => data.subarray(start, start + length) };
}

export function join(pieces: Uint8Array[]): Uint8Array {
  if (pieces.length === 1) return pieces[0];
  const out = new Uint8Array(pieces.reduce((sum, piece) => sum + piece.length, 0));
  let at = 0;
  for (const piece of pieces) {
    out.set(piece, at);
    at += piece.length;
  }
  return out;
}

/** Reads through `load`, whose range is within the file. */
function inBlocks(size: number, load: (start: number, end: number) => Promise<Uint8Array>, first?: Uint8Array): FileBytes {
  const blocks = new Map<number, Promise<Uint8Array>>();
  if (first) blocks.set(0, Promise.resolve(first));
  return {
    size,
    async read(start, length) {
      const end = Math.min(start + length, size);
      if (!(start >= 0 && start < end)) return new Uint8Array(0);
      const from = Math.floor(start / BLOCK);
      const to = Math.floor((end - 1) / BLOCK);
      for (let block = from; block <= to; block++) {
        if (blocks.has(block)) continue;
        let after = block + 1;
        while (after <= to && !blocks.has(after)) after++;
        // Neighbours come together, in one request.
        const loaded = load(block * BLOCK, Math.min(after * BLOCK, size));
        for (let i = block; i < after; i++) {
          const at = (i - block) * BLOCK;
          const part = loaded.then((bytes) => bytes.subarray(at, at + BLOCK));
          part.catch(() => undefined); // reported to who waits for it
          blocks.set(i, part);
        }
        block = after - 1;
      }
      const pieces: Uint8Array[] = [];
      for (let block = from; block <= to; block++) {
        const at = block * BLOCK;
        pieces.push((await blocks.get(block)!).subarray(Math.max(start - at, 0), end - at));
      }
      return join(pieces);
    },
  };
}

/** A download from a server that only sends whole files: read as far as somebody asks. */
function inOrder(body: ReadableStream<Uint8Array>, size: number): FileBytes {
  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let received = 0;
  let isDone = false;
  let reading: Promise<void> = Promise.resolve();
  const readTo = async (end: number) => {
    while (received < end && !isDone) {
      const { done, value } = await reader.read();
      if (done) isDone = true;
      else {
        chunks.push(value);
        received += value.length;
      }
    }
  };
  return {
    size,
    async read(start, length) {
      const end = start + length;
      reading = reading.then(() => readTo(end));
      await reading;
      const pieces: Uint8Array[] = [];
      let at = 0;
      for (const chunk of chunks) {
        if (at < end && at + chunk.length > start) pieces.push(chunk.subarray(Math.max(start - at, 0), end - at));
        at += chunk.length;
      }
      return join(pieces);
    },
  };
}

const UNREACHABLE =
  'The file could not be downloaded. Check its address and the connection. Its server may also not allow this page to read it.';

const NO_SUCH_PART = 416;

async function openUrl(url: string, signal: AbortSignal): Promise<OpenedFile> {
  const get = async (init: RequestInit) => {
    const response = await fetch(url, { ...init, signal }).catch((cause: unknown) => {
      throw signal.aborted ? cause : new FetchError(UNREACHABLE, undefined, { cause });
    });
    if (!response.ok) throw new FetchError(`Could not download the file (HTTP ${response.status}).`, response.status);
    return response;
  };
  // Kept out of the browser's cache: it would put a later download of the whole file together from these
  // parts and the missing ones, and that download can then fail.
  const range = (start: number, end: number): RequestInit => ({ headers: { Range: `bytes=${start}-${end - 1}` }, cache: 'no-store' });
  let response = await get(range(0, BLOCK)).catch((cause: unknown) => {
    // Another site can refuse to be asked for a part (no answer at all), and an empty file has none.
    const { status } = cause as Partial<FetchError>;
    if (signal.aborted || (status && status !== NO_SUCH_PART)) throw cause;
    return get({});
  });
  let size = NaN;
  if (response.status === 206) {
    size = Number(/\/(\d+)$/.exec(response.headers.get('content-range') ?? '')?.[1] ?? NaN);
    if (!size) {
      // Another site has to allow that a page sees this header, but not the length of a whole file.
      const whole = await get({ method: 'HEAD' }).catch(() => null);
      size = Number(whole?.headers.get('content-length') ?? NaN);
    }
    if (!size) response = await get({});
  }
  const name = nameFromDisposition(response.headers.get('content-disposition')) ?? nameFromUrl(url);
  const mime = response.headers.get('content-type');
  if (response.status !== 206) {
    const length = response.headers.has('content-encoding') ? 0 : Number(response.headers.get('content-length'));
    if (length && response.body) return { bytes: inOrder(response.body, length), name, mime };
    return { bytes: inMemory(new Uint8Array(await response.arrayBuffer())), name, mime };
  }
  const load = async (start: number, end: number) => {
    const part = await get(range(start, end));
    if (part.status !== 206) throw new FetchError('The server of the file did not send the part that was asked for.');
    return new Uint8Array(await part.arrayBuffer());
  };
  return { bytes: inBlocks(size, load, new Uint8Array(await response.arrayBuffer())), name, mime };
}

export async function openFile(source: FileSource, signal: AbortSignal): Promise<OpenedFile> {
  if (typeof source === 'string') return openUrl(source, signal);
  if (source instanceof Blob) {
    const load = async (start: number, end: number) => new Uint8Array(await source.slice(start, end).arrayBuffer());
    const name = typeof File !== 'undefined' && source instanceof File ? source.name : 'document';
    const bytes = inBlocks(source.size, load);
    // Most programs list the parts of a file at its end: have it read together with the start.
    if (source.size > 2 * BLOCK) bytes.read(source.size - BLOCK, BLOCK).catch(() => undefined);
    return { bytes, name, mime: source.type || null };
  }
  const data = ArrayBuffer.isView(source)
    ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength)
    : new Uint8Array(source);
  return { bytes: inMemory(data), name: 'document', mime: null };
}
