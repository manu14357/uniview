import { HEAD, LARGE, largeBlob, largeBytes, LargeFile, MOST_BYTES, piecesOf, sizeOf, type Take } from './largeFile';
import type { FileSource } from './types';

export interface LoadedSource {
  /** The content; of a large file only its {@link LargeFile.head}. */
  data: ArrayBuffer;
  /** All of a large file. A download still goes on: it ends when the file is read. */
  large?: LargeFile;
  name: string;
  mime: string | null;
  /** The file itself, where `data` is only what the viewer needs of it. */
  original?: LargeFile;
  /** Tells this version of the file from all others, if something does. */
  identity?: string;
}

/** Asked before a file is read, with its {@link LoadedSource.identity} and size. True leaves `data` empty. */
export type IsKnown = (identity: string, size: number) => Promise<boolean>;

export class FetchError extends Error {
  constructor(
    message: string,
    readonly status?: number,
    options?: ErrorOptions,
  ) {
    super(message, options);
    this.name = 'FetchError';
  }
}

/** File name from the last path segment of a URL, decoded. */
export function nameFromUrl(url: string): string {
  let last: string;
  try {
    const { protocol, pathname } = new URL(url, 'http://local/');
    if (protocol === 'data:' || protocol === 'blob:') return 'document'; // what follows is content, or a number
    last = pathname.slice(pathname.lastIndexOf('/') + 1);
  } catch {
    return 'document';
  }
  try {
    return decodeURIComponent(last) || 'document';
  } catch {
    return last; // a "%" that is only a letter
  }
}

/** File name from a `Content-Disposition` header, if it carries one. */
export function nameFromDisposition(header: string | null): string | null {
  if (!header) return null;
  const star = /filename\*\s*=\s*(?:UTF-8'')?([^;]+)/i.exec(header);
  if (star) {
    try {
      return decodeURIComponent(star[1].trim().replace(/^"|"$/g, ''));
    } catch {
      /* fall through to the plain parameter */
    }
  }
  const plain = /filename\s*=\s*("?)([^";]+)\1/i.exec(header);
  return plain ? plain[2].trim() : null;
}

/** A file with a younger date was probably made by the page, which dates each one anew. */
const JUST_MADE_MS = 10_000;

/** What tells a picked file from all others: its content is not read for it. */
function identityOfFile(file: Blob): string | undefined {
  if (!(file instanceof File) || Math.abs(Date.now() - file.lastModified) < JUST_MADE_MS) return undefined;
  return JSON.stringify(['file', file.name, file.size, file.lastModified]);
}

/** Parts of a signed address, which are others each time it is signed. */
const SIGNED = /^(x-amz-|x-goog-|signature$|expires$|key-pair-id$|awsaccesskeyid$|googleaccessid$)/i;
/** The same for Azure, whose names are too short to be taken alone. */
const SIGNED_AZURE = /^(sig|se|st|sp|sv|sr|spr|sip|ske|skt|sks|skv|skoid|sktid)$/i;

/** The same for a download, from what its server says of the version. */
export function identityOfResponse(url: string, { headers }: Response): string | undefined {
  const version = headers.get('etag') ?? headers.get('last-modified');
  if (!version || /no-store/i.test(headers.get('cache-control') ?? '')) return undefined;
  const address = new URL(url, globalThis.location?.href);
  if (!/^https?:$/.test(address.protocol)) return undefined;
  const isAzure = address.searchParams.has('sig');
  for (const name of [...address.searchParams.keys()]) {
    if (SIGNED.test(name) || (isAzure && SIGNED_AZURE.test(name))) address.searchParams.delete(name);
  }
  address.hash = '';
  return JSON.stringify(['url', address.href, version, headers.get('content-length')]);
}

/** Below this size a download is read in one piece, without progress. */
const SMALL_DOWNLOAD = 4 * 1024 * 1024;

/** Fetch and read a file, with errors that a person understands: each browser has its own words. */
async function download(
  url: string,
  onProgress: ((fraction: number) => void) | undefined,
  signal: AbortSignal,
  isKnown?: IsKnown,
) {
  const explain = (message: string) => (cause: unknown) => {
    throw signal.aborted ? cause : new FetchError(message, undefined, { cause });
  };
  const response = await fetch(url, { signal }).catch(
    explain('The file could not be downloaded. Check its address and the connection. Its server may also not allow this page to read it.'),
  );
  if (!response.ok) {
    throw new FetchError(`Could not download the file (HTTP ${response.status}).`, response.status);
  }
  const identity = identityOfResponse(url, response);
  const size = Number(response.headers.get('content-length')) || 0;
  if (identity && (await isKnown?.(identity, size))) {
    response.body?.cancel().catch(() => undefined);
    return { response, identity, data: new ArrayBuffer(0) };
  }
  const brokeOff = explain('The download of the file broke off. Check the connection, then open the file again.');
  if (response.body && size >= LARGE) {
    const large = await startLarge(url, response, response.body, size, signal, brokeOff);
    return { response, identity, data: large.head, large };
  }
  const data = await readWithProgress(response, onProgress, signal).catch(brokeOff);
  return { response, identity, data };
}

/** Waits for the start of a large file only. */
async function startLarge(
  url: string,
  { headers }: Response,
  body: ReadableStream<Uint8Array>,
  size: number,
  signal: AbortSignal,
  brokeOff: (cause: unknown) => never,
) {
  const reader = body.getReader();
  const first: Uint8Array[] = [];
  let received = 0;
  while (received < HEAD) {
    const { done, value } = await reader.read().catch(brokeOff);
    if (done) break;
    first.push(value);
    received += value.byteLength;
  }
  const head = await new Blob(first as Uint8Array<ArrayBuffer>[]).slice(0, HEAD).arrayBuffer();
  let stream: ReadableStreamDefaultReader<Uint8Array> | undefined = reader;
  const readOn = async function* () {
    const own = stream;
    stream = undefined;
    try {
      if (own) {
        yield* piecesOf(own, first.splice(0));
        return;
      }
      const again = await fetch(url, { signal });
      if (!again.ok || !again.body) throw new Error(`HTTP ${again.status}`);
      yield* piecesOf(again.body.getReader());
    } catch (cause) {
      brokeOff(cause);
    }
  };
  // Of a site that does not say whether it sends parts, it is only worth asking if there is no other way.
  const mayTake = !headers.has('content-encoding') && (headers.get('accept-ranges') === 'bytes' || size > MOST_BYTES);
  const stopWhole = () => {
    stream?.cancel().catch(() => undefined);
    stream = undefined;
  };
  const take = takeFrom(url, size, headers.get('etag'), signal, stopWhole, brokeOff);
  return new LargeFile(size, head, readOn, undefined, signal, mayTake ? take : undefined);
}

/** Parts of a download this close to one another are asked for together. */
const CLOSE = 16 * 1024;
const LONGEST_REQUEST = 16 * 1024 * 1024;
const REQUESTS_AT_ONCE = 6;
/** With more requests than this, the whole file is there sooner. */
const MOST_REQUESTS = 600;

/** Gets parts of a file from its server. `onAnswer` is called once it has sent the first one. */
function takeFrom(
  url: string,
  size: number,
  version: string | null,
  signal: AbortSignal,
  onAnswer: () => void,
  brokeOff: (cause: unknown) => never,
): Take {
  return async (parts, onProgress) => {
    const out = new Uint8Array(sizeOf(parts));
    const requests: { from: number; to: number; copies: [from: number, to: number, at: number][] }[] = [];
    let at = 0;
    let wanted = 0;
    for (const part of parts) {
      if (part instanceof Uint8Array) {
        out.set(part, at);
        at += part.byteLength;
        continue;
      }
      for (let from = part[0]; from < part[1]; ) {
        const last = requests.at(-1);
        const isNear = last && from >= last.to && from - last.to <= CLOSE && from - last.from < LONGEST_REQUEST;
        const request = isNear ? last : { from, to: from, copies: [] };
        if (!isNear) requests.push(request);
        const to = Math.min(part[1], request.from + LONGEST_REQUEST);
        request.to = to;
        request.copies.push([from, to, at]);
        at += to - from;
        wanted += to - from;
        from = to;
      }
    }
    if (requests.length > MOST_REQUESTS) throw new Error('The parts of the file are too scattered.');
    let next = 0;
    let done = 0;
    const getOn = async () => {
      while (next < requests.length) {
        const { from, to, copies } = requests[next++];
        // Not in the cache of the browser, which would put a later download together from these.
        const part = await fetch(url, { signal, headers: { Range: `bytes=${from}-${to - 1}` }, cache: 'no-store' }).catch(brokeOff);
        const total = /\/(\d+)$/.exec(part.headers.get('content-range') ?? '')?.[1];
        const isSame = (!total || Number(total) === size) && part.headers.get('etag') === version;
        const bytes = part.status === 206 && isSame ? new Uint8Array(await part.arrayBuffer().catch(brokeOff)) : null;
        if (bytes?.byteLength !== to - from) {
          part.body?.cancel().catch(() => undefined);
          throw new FetchError('The server did not send the part of the file that was asked for.', part.status);
        }
        onAnswer();
        for (const [start, end, place] of copies) {
          out.set(bytes.subarray(start - from, end - from), place);
          done += end - start;
        }
        onProgress?.(done / wanted);
      }
    };
    await Promise.all(Array.from({ length: Math.min(REQUESTS_AT_ONCE, requests.length) }, getOn));
    return out.buffer;
  };
}

async function readWithProgress(
  response: Response,
  onProgress: ((fraction: number) => void) | undefined,
  signal: AbortSignal,
): Promise<ArrayBuffer> {
  const total = Number(response.headers.get('content-length')) || 0;
  // A small file comes faster in one piece, and too soon to show progress.
  if (!response.body || !total || !onProgress || total < SMALL_DOWNLOAD) return response.arrayBuffer();
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let received = 0;
  for (;;) {
    if (signal.aborted) throw signal.reason ?? new DOMException('Aborted', 'AbortError');
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.byteLength;
    onProgress(Math.min(received / total, 1));
  }
  const out = new Uint8Array(received);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out.buffer;
}

/**
 * Read any supported source into an ArrayBuffer, or for a large one only its
 * start. The returned buffer is always a private copy, so renderers may
 * transfer it to a worker.
 */
export async function loadSource(
  source: FileSource,
  options: { fileName?: string; signal: AbortSignal; onProgress?: (fraction: number) => void; isKnown?: IsKnown },
): Promise<LoadedSource> {
  const { fileName, signal, onProgress, isKnown } = options;
  if (typeof source === 'string') {
    const { response, identity, data, large } = await download(source, onProgress, signal, isKnown);
    const name =
      fileName ?? nameFromDisposition(response.headers.get('content-disposition')) ?? nameFromUrl(source);
    return { data, name, mime: response.headers.get('content-type'), identity, large };
  }
  if (source instanceof Blob) {
    const identity = identityOfFile(source);
    const isHere = identity !== undefined && (await isKnown?.(identity, source.size));
    const large = !isHere && source.size >= LARGE ? await largeBlob(source, signal) : undefined;
    const data = isHere ? new ArrayBuffer(0) : (large?.head ?? (await source.arrayBuffer()));
    const name = fileName ?? (source instanceof File ? source.name : 'document');
    return { data, name, mime: source.type || null, identity, large };
  }
  if ((source instanceof ArrayBuffer || ArrayBuffer.isView(source)) && source.byteLength >= LARGE) {
    const bytes =
      source instanceof ArrayBuffer ? new Uint8Array(source) : new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
    const large = largeBytes(bytes, signal);
    return { data: large.head, name: fileName ?? 'document', mime: null, large };
  }
  if (source instanceof ArrayBuffer) {
    return { data: source.slice(0), name: fileName ?? 'document', mime: null };
  }
  if (ArrayBuffer.isView(source)) {
    const copy = new Uint8Array(source.byteLength);
    copy.set(new Uint8Array(source.buffer, source.byteOffset, source.byteLength));
    return { data: copy.buffer, name: fileName ?? 'document', mime: null };
  }
  throw new TypeError('Unsupported file source.');
}
