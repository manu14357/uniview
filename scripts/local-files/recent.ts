/**
 * Where a file the user just picked lives. A web page never learns that, but
 * the system keeps a list of recently opened files with full paths, and the
 * browser's file dialog adds to it: Windows as shortcuts under Recent, Linux
 * desktops in recently-used.xbel. (macOS keeps no such plain list.)
 */

import { readFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** The paths a recently opened file named `name` may have, newest first. */
export async function recentPaths(name: string): Promise<string[]> {
  if (!name || /[\\/]/.test(name)) return [];
  if (process.platform === 'win32') {
    const recent = join(
      process.env.APPDATA ?? join(homedir(), 'AppData', 'Roaming'),
      'Microsoft',
      'Windows',
      'Recent',
    );
    const link = await readFile(join(recent, `${name}.lnk`)).catch(() => null);
    return link ? shortcutTargets(link) : [];
  }
  const list = await readFile(
    join(homedir(), '.local', 'share', 'recently-used.xbel'),
    'utf8',
  ).catch(() => '');
  const found: string[] = [];
  for (const [, href] of list.matchAll(/<bookmark\s[^>]*href="(file:\/\/[^"]+)"/g)) {
    try {
      const path = fileURLToPath(href.replaceAll('&amp;', '&'));
      if (path.endsWith(`/${name}`)) found.unshift(path);
    } catch {
      // Not a local file.
    }
  }
  return found;
}

/**
 * The paths a Windows shortcut (.lnk) points to, read from its LinkInfo
 * (MS-SHLLINK 2.3): a local path, or a mapped drive and the network share
 * behind it with the rest of the path.
 */
export function shortcutTargets(bytes: Uint8Array): string[] {
  const data = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const u16 = (at: number) => data.getUint16(at, true);
  const u32 = (at: number) => data.getUint32(at, true);
  const text = (at: number, wide: boolean) => {
    let end = at;
    if (wide) {
      while (end + 1 < bytes.length && u16(end)) end += 2;
      return new TextDecoder('utf-16le').decode(bytes.subarray(at, end));
    }
    while (end < bytes.length && bytes[end]) end++;
    return new TextDecoder('latin1').decode(bytes.subarray(at, end));
  };
  try {
    if (bytes.length < 0x4c || u32(0) !== 0x4c) return [];
    const flags = u32(0x14);
    let at = 0x4c;
    if (flags & 0x1) at += 2 + u16(at); // the item ID list
    if (!(flags & 0x2)) return [];
    const info = at;
    const header = u32(info + 4);
    const infoFlags = u32(info + 8);
    const wide = header >= 0x24;
    const suffix =
      wide && u32(info + 32)
        ? text(info + u32(info + 32), true)
        : text(info + u32(info + 24), false);
    const targets: string[] = [];
    if (infoFlags & 0x1) {
      const base =
        wide && u32(info + 28)
          ? text(info + u32(info + 28), true)
          : text(info + u32(info + 16), false);
      targets.push(base + suffix);
    }
    if (infoFlags & 0x2) {
      const network = info + u32(info + 20);
      const netAt = u32(network + 8);
      const deviceAt = u32(network + 12);
      const wideNames = netAt > 0x14;
      const net = wideNames
        ? text(network + u32(network + 20), true)
        : text(network + netAt, false);
      const deviceWide = wideNames ? u32(network + 24) : 0;
      const device = deviceWide
        ? text(network + deviceWide, true)
        : deviceAt
          ? text(network + deviceAt, false)
          : '';
      const tail = suffix ? `\\${suffix}` : '';
      if (u32(network + 4) & 0x1 && device) targets.push(device + tail);
      if (net) targets.push(net + tail);
    }
    return targets.filter(Boolean);
  } catch {
    return [];
  }
}
