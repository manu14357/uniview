import { HEAD, LARGE, largeBlob, largeBytes, LargeFile, piecesOf } from './largeFile';
import type { FileSource } from './types';

export interface LoadedSource {
  /** The content; of a large file only its {@link LargeFile.head}. */
  data: ArrayBuffer;
  /** All of a large file. A download still goes on: it ends when the file is read. */
  large?: LargeFile;
  name: string;
  mime: string | null;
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
export function identityOfFile(file: Blob): string | undefined {
  if (!(file instanceof File) || Math.abs(Date.now() - file.lastModified) < JUST_MADE_MS) return undefined;
  return JSON.stringify(['file', file.name, file.size, file.lastModified]);
}

/** Parts of a signed address, which are others each time it is signed. */
const SIGNED = /^(x-amz-|x-goog-|signature$|expires$|key-pair-id$|awsaccesskeyid$|googleaccessid$)/i;
/** The same for Azure, whose names are too short to be taken alone. */
const SIGNED_AZURE = /^(sig|se|st|sp|sv|sr|spr|sip|ske|skt|sks|skv|skoid|sktid)$/i;

/** The same for a download, from what its server says of the version. `size` is that of the file, if the answer is only a part. */
export function identityOfResponse(url: string, { headers }: Response, size?: number): string | undefined {
  const version = headers.get('etag') ?? headers.get('last-modified');
  if (!version || /no-store/i.test(headers.get('cache-control') ?? '')) return undefined;
  const address = new URL(url, globalThis.location?.href);
  if (!/^https?:$/.test(address.protocol)) return undefined;
  const isAzure = address.searchParams.has('sig');
  for (const name of [...address.searchParams.keys()]) {
    if (SIGNED.test(name) || (isAzure && SIGNED_AZURE.test(name))) address.searchParams.delete(name);
  }
  address.hash = '';
  return JSON.stringify(['url', address.href, version, size === undefined ? headers.get('content-length') : `${size}`]);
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
    const large = await startLarge(url, response.body, size, signal, brokeOff);
    return { response, identity, data: large.head, large };
  }
  const data = await readWithProgress(response, onProgress, signal).catch(brokeOff);
  return { response, identity, data };
}

/** Waits for the start of a large file only. */
async function startLarge(
  url: string,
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
  return new LargeFile(size, head, async function* () {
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
  });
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
