import { FetchError, identityOfFile, identityOfResponse, nameFromDisposition, nameFromUrl } from '../core/loadSource';
import type { FileSource } from '../core/types';

/** A file of which only the parts are read that somebody asks for. */
export interface FileBytes {
  readonly size: number;
  /** Fewer bytes than asked for at the end of the file. */
  read(start: number, length: number): Promise<Uint8Array>;
  /** Whether a place is there or on its way, or comes only after all that is before it. */
  has(start: number): boolean;
  /** Asks for a part that is probably needed, without waiting for it. */
  expect(start: number, length: number): void;
}

export interface OpenOptions {
  signal: AbortSignal;
  fileName?: string;
  /** So much is downloaded at the most from a server that cannot send parts. */
  most?: number;
}

export interface OpenedFile {
  bytes: FileBytes;
  /** So many bytes of the start are there, or on their way. */
  start: number;
  name: string;
  mime: string | null;
  /** Tells this version of the file from all others, if something does; see `loadSource`. */
  identity?: string;
}

const KB = 1024;
/** Parts are read in blocks of this size, which are kept. */
const BLOCK = 16 * KB;
/** So much of the start is read at once: it tells the kind of a file, and often where its picture is. */
const HEAD = 64 * KB;

export function inMemory(data: Uint8Array): FileBytes {
  const read = async (start: number, length: number) => data.subarray(start, start + length);
  return { size: data.length, read, has: () => true, expect: () => undefined };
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

type Load = (start: number, end: number) => Promise<Uint8Array>;

/** A part that is there already, or on its way. */
interface Known {
  start: number;
  end: number;
  bytes: Promise<Uint8Array>;
}

/** Reads through `load`, whose range is within the file. */
function inBlocks(size: number, load: Load, known: Known[]): FileBytes {
  const blocks = new Map<number, Promise<Uint8Array>>();
  const keep = (from: number, to: number, start: number, loaded: Promise<Uint8Array>) => {
    for (let block = from; block <= to; block++) {
      const at = block * BLOCK - start;
      const part = loaded.then((bytes) => bytes.subarray(at, at + BLOCK));
      part.catch(() => undefined); // reported to who waits for it
      if (!blocks.has(block)) blocks.set(block, part);
    }
  };
  // Only blocks that are there as a whole; the last one of the file can be shorter.
  for (const { start, end, bytes } of known) keep(Math.ceil(start / BLOCK), Math.ceil((end === size ? end : end - BLOCK + 1) / BLOCK) - 1, start, bytes);
  const blockOf = (at: number) => Math.floor(at / BLOCK);
  const get = (start: number, end: number) => {
    let [from, to] = [blockOf(start), blockOf(end - 1)];
    while (from <= to && blocks.has(from)) from++;
    while (to > from && blocks.has(to)) to--;
    // In one request, also with a block between them that is there: each request takes longer than that.
    if (from <= to) keep(from, to, from * BLOCK, load(from * BLOCK, Math.min((to + 1) * BLOCK, size)));
  };
  const read = async (start: number, length: number) => {
    const end = Math.min(start + length, size);
    if (!(start >= 0 && start < end)) return new Uint8Array(0);
    get(start, end);
    const pieces: Uint8Array[] = [];
    for (let block = blockOf(start); block * BLOCK < end; block++) {
      const at = block * BLOCK;
      pieces.push((await blocks.get(block)!).subarray(Math.max(start - at, 0), end - at));
    }
    return join(pieces);
  };
  return {
    size,
    read,
    has: (start) => start >= size || blocks.has(blockOf(start)),
    expect: (start, length) => get(Math.max(start, 0), Math.min(start + length, size)),
  };
}

/** A download from a server that only sends whole files: read as far as somebody asks, but not further than `most`. */
function inOrder(body: ReadableStream<Uint8Array>, size: number, most: number): FileBytes {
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
  const read = async (start: number, length: number) => {
    const end = Math.min(start + length, size);
    if (end > most) return new Uint8Array(0);
    reading = reading.then(() => readTo(end));
    await reading;
    const pieces: Uint8Array[] = [];
    let at = 0;
    for (const chunk of chunks) {
      if (at < end && at + chunk.length > start) pieces.push(chunk.subarray(Math.max(start - at, 0), end - at));
      at += chunk.length;
    }
    return join(pieces);
  };
  return { size, read, has: () => true, expect: () => undefined };
}

const UNREACHABLE =
  'The file could not be downloaded. Check its address and the connection. Its server may also not allow this page to read it.';

const NO_SUCH_PART = 416;
const PART = 206;

/**
 * Where the pictures of large files were found: how much of the start and of
 * the end is asked for at once, before anything is known of the file.
 */
const PLACES: [name: RegExp, start: number, end: number][] = [
  [/\.iam$/i, 128 * KB, 0],
  [/\.ipt$/i, 64 * KB, 160 * KB],
  // The list of the parts of the file is at its end, and most pictures are close to it.
  [/\.sld(prt|asm)$/i, 16 * KB, 128 * KB],
  [/\.prt$/i, 32 * KB, 32 * KB],
  [/\.(cat(part|product)|f3[dz]|fcstd|e(prt|asm))$/i, 16 * KB, 64 * KB],
];

/** Another site has to be asked first whether it allows a request for the end of a file. */
function isOwnSite(url: string): boolean {
  const { location } = globalThis;
  if (!URL.canParse(url, location?.href)) return false;
  const { origin, protocol } = new URL(url, location?.href);
  return /^https?:$/.test(protocol) && (!location || origin === location.origin);
}

async function openUrl(url: string, { signal, fileName = nameFromUrl(url), most = Infinity }: OpenOptions): Promise<OpenedFile> {
  const get = async (init: RequestInit) => {
    const response = await fetch(url, { ...init, signal }).catch((cause: unknown) => {
      throw signal.aborted ? cause : new FetchError(UNREACHABLE, undefined, { cause });
    });
    if (!response.ok) throw new FetchError(`Could not download the file (HTTP ${response.status}).`, response.status);
    return response;
  };
  // Kept out of the browser's cache: it would put a later download of the whole file together from these
  // parts and the missing ones, and that download can then fail.
  const range = (part: string): RequestInit => ({ headers: { Range: `bytes=${part}` }, cache: 'no-store' });
  const [, atStart, atEnd] = PLACES.find(([name]) => name.test(fileName)) ?? [null, HEAD, 0];
  const last = atEnd > 0 && isOwnSite(url) ? get(range(`-${atEnd}`)) : undefined;
  last?.catch(() => undefined); // it is asked for again when it is needed
  let response = await get(range(`0-${atStart - 1}`)).catch((cause: unknown) => {
    // Another site can refuse to be asked for a part (no answer at all), and an empty file has none.
    const { status } = cause as Partial<FetchError>;
    if (signal.aborted || (status && status !== NO_SUCH_PART)) throw cause;
    return get({});
  });
  let size = NaN;
  if (response.status === PART) {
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
  if (response.status !== PART) {
    last?.then(({ body }) => body?.cancel()).catch(() => undefined);
    const length = response.headers.has('content-encoding') ? 0 : Number(response.headers.get('content-length'));
    if (length && response.body) return { bytes: inOrder(response.body, length, most), start: atStart, name, mime };
    return { bytes: inMemory(new Uint8Array(await response.arrayBuffer())), start: atStart, name, mime };
  }
  const load: Load = async (start, end) => {
    const part = await get(range(`${start}-${end - 1}`));
    if (part.status !== PART) throw new FetchError('The server of the file did not send the part that was asked for.');
    return new Uint8Array(await part.arrayBuffer());
  };
  const known: Known[] = [{ start: 0, end: Math.min(atStart, size), bytes: response.arrayBuffer().then((data) => new Uint8Array(data)) }];
  if (atEnd > 0 && size > atStart) {
    const start = Math.max(size - atEnd, 0);
    const again = () => load(start, size);
    const sent = async (part: Response) => {
      // Some servers take "the last bytes" for the first ones.
      const isEnd = part.headers.get('content-range')?.startsWith(`bytes ${start}-`);
      if (part.status === PART && isEnd) return new Uint8Array(await part.arrayBuffer());
      part.body?.cancel().catch(() => undefined);
      return again();
    };
    known.push({ start, end: size, bytes: last ? last.then(sent, again) : again() });
  }
  return { bytes: inBlocks(size, load, known), start: atStart, name, mime, identity: identityOfResponse(url, response, size) };
}

export async function openFile(source: FileSource, options: OpenOptions): Promise<OpenedFile> {
  if (typeof source === 'string') return openUrl(source, options);
  if (source instanceof Blob) {
    const load: Load = async (start, end) => new Uint8Array(await source.slice(start, end).arrayBuffer());
    const name = typeof File !== 'undefined' && source instanceof File ? source.name : 'document';
    // Most programs list the parts of a file at its end: have it read together with the start.
    const start = source.size - HEAD;
    const known = start > HEAD ? [{ start, end: source.size, bytes: load(start, source.size) }] : [];
    return { bytes: inBlocks(source.size, load, known), start: HEAD, name, mime: source.type || null, identity: identityOfFile(source) };
  }
  const data = ArrayBuffer.isView(source)
    ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength)
    : new Uint8Array(source);
  return { bytes: inMemory(data), start: HEAD, name: 'document', mime: null };
}
