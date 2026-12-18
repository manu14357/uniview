import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { moved, moveOf, nearby } from '../../scripts/local-files/paths';
import { shortcutTargets } from '../../scripts/local-files/recent';

describe('finding a part an assembly stored by path', () => {
  const folder = join('A:', 'Archive', 'Projects', 'job');

  it('looks next to the assembly first, then under the stored folders', () => {
    const places = nearby('W:\\Projects\\job\\Parts\\bolt.ipt', folder).map((p) => p.place);
    expect(places[0]).toBe(join(folder, 'bolt.ipt'));
    expect(places[1]).toBe(join(folder, '..', 'bolt.ipt'));
    expect(places).toContain(join(folder, 'Parts', 'bolt.ipt'));
    expect(new Set(places.map((p) => p.toLowerCase())).size).toBe(places.length);
  });

  it('learns where a project moved and sends other parts there', () => {
    const move = moveOf('W:\\Projects\\job\\bolt.ipt', folder, 0);
    expect(move).toEqual({ from: 'W:', to: join('A:', 'Archive') });
    expect(moved('w:\\projects\\other\\nut.ipt', move!)).toBe(join('A:', 'Archive', 'projects', 'other', 'nut.ipt'));
    expect(moved('R:\\library\\nut.ipt', move!)).toBeNull();
  });

  it('keeps folders matched below the assembly out of the move', () => {
    const move = moveOf('\\\\server\\cad\\job\\Parts\\bolt.ipt', folder, 1);
    expect(move).toEqual({ from: 'server\\cad', to: join('A:', 'Archive', 'Projects') });
  });
});

describe('reading a Windows shortcut', () => {
  const cString = (text: string) => [...Buffer.from(text + '\0', 'latin1')];
  const u32 = (n: number) => [n & 255, (n >> 8) & 255, (n >> 16) & 255, n >>> 24];
  const shortcut = (info: number[]) => {
    const header = new Array(0x4c).fill(0);
    header.splice(0, 4, ...u32(0x4c));
    header.splice(0x14, 4, ...u32(0x2)); // has LinkInfo, no item ID list
    return new Uint8Array([...header, ...info]);
  };

  it('gives a local path', () => {
    const volume = [...u32(0x10), ...new Array(12).fill(0)];
    const base = cString('C:\\jobs\\top.iam');
    const head = 0x1c;
    const info = [
      ...u32(head + volume.length + base.length + 1),
      ...u32(head),
      ...u32(0x1), // a volume and a local path
      ...u32(head),
      ...u32(head + volume.length),
      ...u32(0),
      ...u32(head + volume.length + base.length),
      ...volume,
      ...base,
      0,
    ];
    expect(shortcutTargets(shortcut(info))).toEqual(['C:\\jobs\\top.iam']);
  });

  it('gives a mapped drive and its network share', () => {
    const net = cString('\\\\server\\work');
    const device = cString('W:');
    const link = [...u32(0x14 + net.length + device.length), ...u32(0x1), ...u32(0x14), ...u32(0x14 + net.length), ...u32(0), ...net, ...device];
    const suffix = cString('jobs\\top.iam');
    const head = 0x1c;
    const info = [
      ...u32(head + link.length + suffix.length),
      ...u32(head),
      ...u32(0x2), // a network link and a path below it
      ...u32(0),
      ...u32(0),
      ...u32(head),
      ...u32(head + link.length),
      ...link,
      ...suffix,
    ];
    expect(shortcutTargets(shortcut(info))).toEqual(['W:\\jobs\\top.iam', '\\\\server\\work\\jobs\\top.iam']);
  });

  it('ignores anything else', () => {
    expect(shortcutTargets(new Uint8Array(10))).toEqual([]);
    expect(shortcutTargets(shortcut([1, 2, 3]))).toEqual([]);
  });
});
