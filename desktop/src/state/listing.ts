import type { Entry } from '../entry';
import { encodePiece, isRemote, parentOf as remoteParentOf } from '../remote/address';
import type { Listing } from '../types';

// As src-tauri/src/item.rs packs them.
const FOLDER = 1;
const HIDDEN = 2;
const LINK = 4;
const READ_ONLY = 8;
const ONLINE = 16;
const CUT = 1;
const ARCHIVE = 2;
const MORE = 4;
/** The numbers begin here. */
const HEAD = 16;

/** On macOS a name can have a `\` in it. */
const separatorOf = (path: string) => (path.startsWith('/') || (path.includes('/') && !path.includes('\\')) ? '/' : '\\');

/** What a path cannot go above: a drive, a share, or `/`. */
const rootOf = (path: string) => (/^(?:\\\\\?\\)?[a-z]:[\\/]?/i.exec(path) ?? /^\\\\(?:\?\\UNC\\)?[^\\]+(?:\\[^\\]+)?\\?/i.exec(path) ?? /^\//.exec(path) ?? [''])[0];

const lastCut = (path: string, separator: string) => (separator === '/' ? path.lastIndexOf('/') : Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')));

function parentOf(path: string): string | null {
  if (isRemote(path)) return remoteParentOf(path);
  const separator = separatorOf(path);
  const root = rootOf(path);
  const below = path.slice(root.length).replace(separator === '/' ? /\/+$/ : /[\\/]+$/, '');
  if (!below) return null;
  const cut = lastCut(below, separator);
  if (cut >= 0) return root + below.slice(0, cut);
  // Only the root of a drive ends with a separator.
  return root.startsWith('\\\\') && !root.includes(':') ? root.replace(/\\$/, '') : root || null;
}

/** Reads what `pack` in src-tauri/src/item.rs wrote. `started`: when it was asked for. */
export function unpack(bytes: ArrayBuffer, started: number): Listing {
  const head = new DataView(bytes);
  const count = head.getUint32(0, true);
  const what = head.getUint32(4, true);
  const readMs = head.getFloat64(8, true);
  const sizes = new Float64Array(bytes, HEAD, count);
  const modified = new Float64Array(bytes, HEAD + count * 8, count);
  const created = new Float64Array(bytes, HEAD + count * 16, count);
  const flags = new Uint8Array(bytes, HEAD + count * 24, count);
  const pathLength = head.getUint32(HEAD + count * 25, true);
  const pathStart = HEAD + count * 25 + 4;
  const text = new TextDecoder('utf-8', { ignoreBOM: true });
  const path = text.decode(new Uint8Array(bytes, pathStart, pathLength));
  const allNames = text.decode(new Uint8Array(bytes, pathStart + pathLength));
  const names = allNames.split('\0');

  const separator = separatorOf(path);
  const start = path.endsWith(separator) ? path : path + separator;
  const isFar = isRemote(path);
  // Only a search gives names with folders in them.
  const hasFolders = lastCut(allNames, separator) >= 0;
  const entries = new Array<Entry>(count);
  for (let i = 0; i < count; i++) {
    const name = names[i];
    const flag = flags[i];
    const entry: Entry = {
      name: hasFolders ? name.slice(lastCut(name, separator) + 1) : name,
      path: start + (isFar ? name.split('/').map(encodePiece).join('/') : name),
      isFolder: (flag & FOLDER) !== 0,
      size: sizes[i],
      modified: modified[i],
    };
    if (created[i]) entry.created = created[i];
    if (flag & HIDDEN) entry.isHidden = true;
    if (flag & LINK) entry.isLink = true;
    if (flag & READ_ONLY) entry.isReadOnly = true;
    if (flag & ONLINE) entry.isOnline = true;
    entries[i] = entry;
  }
  const listing: Listing = { path, parent: parentOf(path), entries, isCut: (what & CUT) !== 0, isArchive: (what & ARCHIVE) !== 0, readMs, totalMs: performance.now() - started };
  if (what & MORE) listing.isPartial = true;
  return listing;
}

const isSame = (a: Entry, b: Entry) =>
  a.path === b.path && a.size === b.size && a.modified === b.modified && a.isFolder === b.isFolder && a.created === b.created && a.isHidden === b.isHidden && a.isLink === b.isLink && a.isReadOnly === b.isReadOnly && a.isOnline === b.isOnline;

/** The new listing with the entry objects of the one before where nothing changed, so that their rows need not be drawn again. */
export function withKept(before: Listing | null, next: Listing): Listing {
  if (!before) return next;
  const old = before.entries;
  let places: Map<string, number> | null = null;
  let at = 0;
  let isAllSame = old.length === next.entries.length;
  const entries = next.entries.map((entry, i) => {
    // Mostly both have the same order, and nothing has to be looked up.
    if (old[at]?.path !== entry.path) {
      places ??= new Map(old.map(({ path }, place) => [path, place]));
      const place = places.get(entry.path);
      if (place === undefined) {
        isAllSame = false;
        return entry;
      }
      at = place;
    }
    const kept = isSame(old[at], entry) ? old[at] : entry;
    if (kept !== old[i]) isAllSame = false;
    at++;
    return kept;
  });
  return { ...next, entries: isAllSame ? old : entries };
}
