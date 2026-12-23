import { detectFormat, formatFamily } from '../core/formats';
import type { FileSource, SupportedFormat } from '../core/types';
import { isSolidWorks, isZip } from './archive';
import { isCompound } from './compound';
import { openFile, type FileBytes, type OpenedFile } from './fileBytes';
import { contentOf, startsWith, type Picture, type SavedImage } from './picture';
import { fromArchive, fromCompound, READERS } from './programs';

/** The picture that a CAD program saved in a file. */
export interface FilePreview {
  /** A PNG, JPEG or BMP picture. */
  blob: Blob;
  width: number;
  height: number;
}

/** So much of a file tells its kind, and of some kinds also where the picture is. */
const HEAD = 32 * 1024;

async function savedPicture(file: FileBytes, head: Uint8Array): Promise<Picture | null> {
  if (head.length < 32) return null;
  if (isCompound(head)) return fromCompound(file);
  if (isZip(head) || isSolidWorks(head)) return fromArchive(file, head);
  const read = READERS.find(([start]) => startsWith(head, start))?.[1];
  return read ? read(file, head) : null;
}

const canDecode = () => typeof createImageBitmap !== 'undefined' && (typeof OffscreenCanvas !== 'undefined' || typeof document !== 'undefined');

interface Found {
  preview: FilePreview;
  /** The same, decoded. Left out where pictures cannot be decoded, as in Node.js. */
  saved?: SavedImage;
}

async function previewIn(file: FileBytes, head: Uint8Array): Promise<Found | null> {
  const found = await savedPicture(file, head).catch((cause: unknown) => {
    if (cause instanceof RangeError) return null; // a damaged file names places outside of itself
    throw cause;
  });
  if (!found) return null;
  const { data, type, width, height } = found;
  const blob = new Blob([data as Uint8Array<ArrayBuffer>], { type });
  const preview = { blob, width, height };
  if (!canDecode()) return { preview };
  const image = await createImageBitmap(blob).catch(() => null);
  // A picture that the browser cannot decode is as good as none.
  if (!image) return null;
  const saved = contentOf(image);
  if (saved) return { preview, saved };
  image.close();
  return null;
}

/** Open a file for as long as `read` needs it. */
async function withFile<T>(
  source: FileSource,
  signal: AbortSignal | undefined,
  read: (file: OpenedFile, head: Uint8Array) => Promise<T>,
): Promise<T> {
  const reading = new AbortController();
  const stop = () => reading.abort(signal?.reason);
  if (signal?.aborted) stop();
  signal?.addEventListener('abort', stop, { once: true });
  try {
    reading.signal.throwIfAborted();
    const file = await openFile(source, reading.signal);
    const result = await read(file, await file.bytes.read(0, HEAD));
    signal?.throwIfAborted();
    return result;
  } finally {
    signal?.removeEventListener('abort', stop);
    reading.abort(); // the rest of a download is not needed
  }
}

export interface ModelPreview {
  name: string;
  format: SupportedFormat;
  /** Bytes of the file. */
  size: number;
  picture: SavedImage | null;
}

/** For the viewer: the picture of a 3D model, or `null` if the file is something else. */
export function previewModel(
  source: FileSource,
  { fileName, explicit, signal }: { fileName?: string; explicit?: SupportedFormat; signal: AbortSignal },
): Promise<ModelPreview | null> {
  return withFile(source, signal, async ({ bytes, name: ownName, mime }, head) => {
    const name = fileName ?? ownName;
    const format = detectFormat({ name, mime, data: head.slice().buffer, explicit });
    if (!bytes.size || !format || formatFamily(format) !== 'model') return null;
    return { name, format, size: bytes.size, picture: (await previewIn(bytes, head))?.saved ?? null };
  });
}

/**
 * The picture that a CAD program saved in a file, or `null` if there is none
 * or nothing is on it. Only the parts of the file that lead to the picture are
 * read, also of a URL if its server can send parts. Nothing is kept.
 *
 * It also works outside of a browser, as in Node.js, where it cannot tell
 * whether a picture is blank.
 */
export function readPreview(source: FileSource, { signal }: { signal?: AbortSignal } = {}): Promise<FilePreview | null> {
  return withFile(source, signal, async ({ bytes }, head) => {
    const found = await previewIn(bytes, head);
    found?.saved?.image.close();
    return found?.preview ?? null;
  });
}
