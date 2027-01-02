/**
 * Paths of files that are not on a drive: `ftp://user@host:port/folder/file` and `phone://device/storage/folder`.
 * desktop/src-tauri/src/remote/address.rs writes the same ones. They always have `/` between their pieces.
 */
export const isRemote = (path: string): boolean => /^(?:ftps?|sftp|phone):[\\/]/i.test(path);

/** In a phone, folders are only looked into one by one: a search would take minutes. */
export const canSearchBelow = (path: string): boolean => !/^phone:/i.test(path);

/** Files of more bytes are not fetched only to be looked at. src-tauri/src/remote/mod.rs has the same limit. */
const LARGEST_LOOK = 2 ** 30;
export const isTooFar = ({ path, size }: { path: string; size: number }): boolean =>
  isRemote(path) && size > LARGEST_LOOK;
export const TOO_FAR =
  'This file is larger than 1 GB, which is too much to fetch only to look at it. Copy it to this computer first.';

/** Letters that would end a piece of an address, or that cannot be seen. */
// eslint-disable-next-line no-control-regex
const SPECIAL = /[\u0000-\u001f\u007f-\u009f%/\\?#"]/g;

/** The name of a file as a piece of an address. */
export const encodePiece = (name: string): string =>
  name.replace(SPECIAL, (letter) => encodeURIComponent(letter));

/** What a piece of an address means. A `%` that is not followed by a number stands for itself. */
export function decodePiece(piece: string): string {
  if (!piece.includes('%')) return piece;
  const bytes = new TextEncoder().encode(piece);
  const out: number[] = [];
  for (let at = 0; at < bytes.length; at++) {
    const number =
      bytes[at] === 37
        ? /^[0-9a-f]{2}$/i.exec(String.fromCharCode(bytes[at + 1] ?? 0, bytes[at + 2] ?? 0))
        : null;
    out.push(number ? parseInt(number[0], 16) : bytes[at]);
    if (number) at += 2;
  }
  return new TextDecoder().decode(new Uint8Array(out));
}

/** The server or device of a path, and what is behind it. */
function split(path: string): [root: string, pieces: string[]] {
  const plain = path.replace(/\\/g, '/');
  const [root] = /^[a-z]+:\/\/[^/]*/i.exec(plain) ?? [plain];
  return [root, plain.slice(root.length).split('/').filter(Boolean)];
}

/** What servers and devices are called, by their address. */
const names = new Map<string, string>();
export function nameRoots(known: readonly { address: string; name: string }[]) {
  names.clear();
  for (const { address, name } of known) names.set(address.toLowerCase(), name);
}

export const rootOf = (path: string): string => split(path)[0];

function rootName(root: string): string {
  const known = names.get(root.toLowerCase());
  if (known) return known;
  // The number of a device says nothing to people.
  if (/^phone:/i.test(root)) return 'Phone';
  return decodePiece(root.replace(/^[a-z]+:\/\//i, '').replace(/^.*@/, ''));
}

/** The name of a file, as people know it, or of its server. */
export function lastName(path: string): string {
  const [root, pieces] = split(path);
  return pieces.length ? decodePiece(pieces[pieces.length - 1]) : rootName(root);
}

/** The folder that something is in. What is at the top is in itself. */
export function folderAbove(path: string): string {
  const [root, pieces] = split(path);
  return [root, ...pieces.slice(0, -1)].join('/');
}

export const parentOf = (path: string): string | null =>
  split(path)[1].length ? folderAbove(path) : null;

/** The folders that lead to a path, from the server on. */
export function stepsTo(path: string): { name: string; path: string }[] {
  const [root, pieces] = split(path);
  return [
    { name: rootName(root), path: root },
    ...pieces.map((piece, i) => ({
      name: decodePiece(piece),
      path: [root, ...pieces.slice(0, i + 1)].join('/'),
    })),
  ];
}

export interface Typed {
  host: string;
  port: number;
  user: string;
  password: string;
  /** From the top of the server on, as people write it. */
  folder: string;
}

/** What is in a whole address that is typed or pasted. `null` if it is not one of a server. */
export function readAddress(text: string): Typed | null {
  const found =
    /^\s*(?:ftps?|ftpes):\/\/(?:([^/]*)@)?(\[[^\]/]+\]|[^:/\s]+)(?::(\d{1,5}))?(\/[^\r\n]*)?$/i.exec(
      text.replace(/\\/g, '/'),
    );
  if (!found) return null;
  const [, login = '', host, port, folder = ''] = found;
  const colon = login.indexOf(':');
  const number = port ? Number(port) : 21;
  if (number < 1 || number > 65535) return null;
  return {
    host: host.replace(/^\[|\]$/g, '').toLowerCase(),
    port: number,
    user: decodePiece(colon < 0 ? login : login.slice(0, colon)),
    password: colon < 0 ? '' : decodePiece(login.slice(colon + 1)),
    folder: folder.trim().split('/').map(decodePiece).join('/').replace(/\/+$/, ''),
  };
}
