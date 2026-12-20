import type { FileSource } from './types';

export interface LoadedSource {
  data: ArrayBuffer;
  name: string;
  mime: string | null;
}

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

/** Below this size a download is read in one piece, without progress. */
const SMALL_DOWNLOAD = 4 * 1024 * 1024;

/** Fetch and read a file, with errors that a person understands: each browser has its own words. */
async function download(url: string, onProgress: ((fraction: number) => void) | undefined, signal: AbortSignal) {
  const explain = (message: string) => (cause: unknown) => {
    throw signal.aborted ? cause : new FetchError(message, undefined, { cause });
  };
  const response = await fetch(url, { signal }).catch(
    explain('The file could not be downloaded. Check its address and the connection. Its server may also not allow this page to read it.'),
  );
  if (!response.ok) {
    throw new FetchError(`Could not download the file (HTTP ${response.status}).`, response.status);
  }
  const data = await readWithProgress(response, onProgress, signal).catch(
    explain('The download of the file broke off. Check the connection, then open the file again.'),
  );
  return { response, data };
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
 * Read any supported source into an ArrayBuffer. The returned buffer is
 * always a private copy, so renderers may transfer it to a worker.
 */
export async function loadSource(
  source: FileSource,
  options: { fileName?: string; signal: AbortSignal; onProgress?: (fraction: number) => void },
): Promise<LoadedSource> {
  const { fileName, signal, onProgress } = options;
  if (typeof source === 'string') {
    const { response, data } = await download(source, onProgress, signal);
    const name =
      fileName ?? nameFromDisposition(response.headers.get('content-disposition')) ?? nameFromUrl(source);
    return { data, name, mime: response.headers.get('content-type') };
  }
  if (source instanceof Blob) {
    const data = await source.arrayBuffer();
    const name = fileName ?? (source instanceof File ? source.name : 'document');
    return { data, name, mime: source.type || null };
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
