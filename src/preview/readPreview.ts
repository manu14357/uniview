import { detectFormat, formatFamily } from '../core/formats';
import type { FileSource, SupportedFormat } from '../core/types';
import { isSolidWorks, isZip } from './archive';
import { isCompound } from './compound';
import { openFile, type FileBytes, type OpenedFile, type OpenOptions } from './fileBytes';
import { contentOf, startsWith, type Picture, type SavedImage } from './picture';
import { fromArchive, fromCompound, READERS } from './programs';

/** The picture that a CAD program saved in a file. */
export interface FilePreview {
  /** A PNG, JPEG or BMP picture. */
  blob: Blob;
  width: number;
  height: number;
}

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

/** Opens a file for as long as `read` needs it. */
export async function withFile<T>(
  source: FileSource,
  { signal, ...options }: Partial<OpenOptions>,
  read: (file: OpenedFile, head: Uint8Array) => Promise<T>,
): Promise<T> {
  const reading = new AbortController();
  const stop = () => reading.abort(signal?.reason);
  if (signal?.aborted) stop();
  signal?.addEventListener('abort', stop, { once: true });
  try {
    reading.signal.throwIfAborted();
    const file = await openFile(source, { ...options, signal: reading.signal });
    const result = await read(file, await file.bytes.read(0, file.start));
    signal?.throwIfAborted();
    return result;
  } finally {
    signal?.removeEventListener('abort', stop);
    reading.abort(); // the rest of a download is not needed
  }
}

/** What is known of a 3D model without reading all of its file. */
export interface ModelFile {
  name: string;
  format: SupportedFormat;
  /** Bytes of the file. */
  size: number;
  /** Tells this version of the file from all others, if something does. */
  identity?: string;
}

export interface ModelPreview extends ModelFile {
  picture: SavedImage | null;
}

type ModelOptions = OpenOptions & { explicit?: SupportedFormat };

function describe({ bytes: { size }, name: ownName, mime, identity }: OpenedFile, head: Uint8Array, { fileName, explicit }: ModelOptions): ModelFile | null {
  const name = fileName ?? ownName;
  const format = detectFormat({ name, mime, data: head.slice().buffer, explicit });
  return size && format && formatFamily(format) === 'model' ? { name, format, size, identity } : null;
}

/** What a file is, or `null` if it is not a 3D model. */
export function modelFile(source: FileSource, options: ModelOptions): Promise<ModelFile | null> {
  return withFile(source, options, async (file, head) => describe(file, head, options));
}

/** For the viewer: the picture of a 3D model, or `null` if the file is something else. */
export function previewModel(source: FileSource, options: ModelOptions): Promise<ModelPreview | null> {
  return withFile(source, options, async (file, head) => {
    const model = describe(file, head, options);
    return model && { ...model, picture: (await previewIn(file.bytes, head))?.saved ?? null };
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
  return withFile(source, { signal }, async ({ bytes }, head) => {
    const found = await previewIn(bytes, head);
    found?.saved?.image.close();
    return found?.preview ?? null;
  });
}
