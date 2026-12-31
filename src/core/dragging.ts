import type { FileSource } from './types';

/** What a page reads that a file is dropped on. */
export interface DraggedFile {
  name: string;
  /** Where the file is, if it was given as a URL. */
  url?: string;
  /** The file itself, if it was given as one and is dropped on the same page. */
  file?: Blob;
}

const KIND = 'application/x-uniview-file';
/** So long a browser may take to begin with reading a file that was dropped on the desktop. */
const KEPT_MS = 60_000;

/**
 * The file that is being dragged from this page. Bytes do not go through the
 * browser's own store, and some builds of WebKit lose what they do not know there.
 */
let dragged: (DraggedFile & { id: string }) | null = null;
let count = 0;
const forget = () => (dragged = null);

const nameOf = (source: FileSource) => {
  if (typeof source !== 'string') return source instanceof File ? source.name : 'file';
  const { pathname } = new URL(source, document.baseURI);
  return decodeURIComponent(pathname.slice(pathname.lastIndexOf('/') + 1)) || 'file';
};

/**
 * Lets a file be dragged from an element of the page: call it from `onDragStart`.
 * It can be dropped where {@link getDraggedFile} is asked for it. In Chrome and
 * Edge also on the desktop or in a folder, which saves a copy there; for a URL the
 * browser downloads it, with the user's cookies.
 */
export function setDraggedFile(data: DataTransfer, source: FileSource, name = nameOf(source)): void {
  const isUrl = typeof source === 'string';
  const file = isUrl ? undefined : source instanceof Blob ? source : new Blob([source as BlobPart]);
  const url = file ? URL.createObjectURL(file) : new URL(source as string, document.baseURI).href;
  const id = String(++count);
  dragged = file ? { id, name, file } : { id, name, url };
  // It comes after the drop. An element that is gone by then has none: then the next click ends it.
  for (const event of ['dragend', 'pointerdown']) document.addEventListener(event, forget, { capture: true, once: true });
  if (file) setTimeout(() => URL.revokeObjectURL(url), KEPT_MS);
  data.effectAllowed = 'copy';
  data.setData(KIND, JSON.stringify({ name, url: isUrl ? url : undefined, id }));
  // The name ends at a colon, and must be one that a file can have.
  data.setData('DownloadURL', `application/octet-stream:${name.replace(/[\\/:*?"<>|]/g, '_')}:${url}`);
}

/** Whether a file of {@link setDraggedFile} is above an element: then `onDragOver` allows the drop with `preventDefault`. */
export const hasDraggedFile = (data: DataTransfer): boolean => data.types.includes(KIND) || dragged !== null;

/** The file that was dropped, in `onDrop`. `null` for anything else, such as a file from the computer. */
export function getDraggedFile(data: DataTransfer): DraggedFile | null {
  const own = dragged && (dragged.file ? { name: dragged.name, file: dragged.file } : { name: dragged.name, url: dragged.url });
  const text = data.getData(KIND);
  if (!text) return own;
  try {
    const { name, url, id } = JSON.parse(text) as { name?: unknown; url?: unknown; id?: unknown };
    if (typeof name !== 'string') return null;
    if (typeof url === 'string') return { name, url };
    // From another page there is only the name.
    return dragged?.id === id ? own : null;
  } catch {
    return null;
  }
}
