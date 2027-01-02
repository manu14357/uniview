import { describe, expect, it } from 'vitest';
import { unpack, withKept } from '../../desktop/src/state/listing';

interface Item {
  name: string;
  size?: number;
  modified?: number;
  created?: number;
  flags?: number;
}

/** As `pack` in desktop/src-tauri/src/item.rs. */
function pack(path: string, items: Item[], what = 0, readMs = 1.5): ArrayBuffer {
  const text = new TextEncoder();
  const [folder, names] = [text.encode(path), text.encode(items.map(({ name }) => `${name}\0`).join(''))];
  const count = items.length;
  const bytes = new ArrayBuffer(16 + count * 25 + 4 + folder.length + names.length);
  const view = new DataView(bytes);
  view.setUint32(0, count, true);
  view.setUint32(4, what, true);
  view.setFloat64(8, readMs, true);
  items.forEach(({ size = 0, modified = 0, created = 0, flags = 0 }, i) => {
    view.setFloat64(16 + i * 8, size, true);
    view.setFloat64(16 + (count + i) * 8, modified, true);
    view.setFloat64(16 + (count * 2 + i) * 8, created, true);
    view.setUint8(16 + count * 24 + i, flags);
  });
  view.setUint32(16 + count * 25, folder.length, true);
  new Uint8Array(bytes).set(folder, 20 + count * 25);
  new Uint8Array(bytes).set(names, 20 + count * 25 + folder.length);
  return bytes;
}
const read = (path: string, items: Item[] = [], what = 0) => unpack(pack(path, items, what), performance.now());

describe('a folder as it comes from Rust', () => {
  it('has all that is known of its entries, and nothing that is not', () => {
    const { entries, totalMs, ...about } = read('C:\\Gärten', [{ name: 'Häuser', flags: 1 }, { name: 'a.stp', size: 5e9, modified: 1_700_000_000_123, created: 7, flags: 2 | 4 | 8 | 16 }], 1);
    expect(about).toEqual({ path: 'C:\\Gärten', parent: 'C:\\', isCut: true, isArchive: false, readMs: 1.5 });
    expect(totalMs).toBeGreaterThanOrEqual(0);
    expect(entries).toStrictEqual([
      { name: 'Häuser', path: 'C:\\Gärten\\Häuser', isFolder: true, size: 0, modified: 0 },
      { name: 'a.stp', path: 'C:\\Gärten\\a.stp', isFolder: false, size: 5e9, modified: 1_700_000_000_123, created: 7, isHidden: true, isLink: true, isReadOnly: true, isOnline: true },
    ]);
  });

  it('can be empty, or inside of an archive', () => {
    expect(read('/work/a.zip', [], 2)).toMatchObject({ entries: [], isCut: false, isArchive: true, parent: '/work' });
  });

  it('joins paths without a second separator behind a root', () => {
    const first = (path: string) => read(path, [{ name: 'a.stp' }]).entries[0].path;
    expect(['C:\\', '/', '/Users/ada', '\\\\server\\work'].map(first)).toEqual(['C:\\a.stp', '/a.stp', '/Users/ada/a.stp', '\\\\server\\work\\a.stp']);
  });

  it.each([
    ['C:\\', null],
    ['C:\\work', 'C:\\'],
    ['C:\\work\\parts', 'C:\\work'],
    ['C:\\work\\parts\\', 'C:\\work'],
    ['\\\\server\\share', null],
    ['\\\\server\\share\\', null],
    ['\\\\server\\share\\a', '\\\\server\\share'],
    ['\\\\server\\share\\a\\b', '\\\\server\\share\\a'],
    ['/', null],
    ['/Users', '/'],
    ['/Users/ada', '/Users'],
    ['/Users/a\\b', '/Users'],
  ])('knows the folder above %s', (path, parent) => expect(read(path).parent).toBe(parent));

  it('has only the last piece as the name of what a search found', () => {
    const { entries } = read('C:\\work', [{ name: 'a.stp' }, { name: 'old\\deep\\b.stp' }]);
    expect(entries.map(({ name, path }) => [name, path])).toEqual([
      ['a.stp', 'C:\\work\\a.stp'],
      ['b.stp', 'C:\\work\\old\\deep\\b.stp'],
    ]);
    // On macOS that is a letter like others.
    expect(read('/work', [{ name: 'a\\b.stp' }]).entries[0].name).toBe('a\\b.stp');
  });

  it('is quick with very many', () => {
    const bytes = pack('C:\\work', Array.from({ length: 200_000 }, (_, i) => ({ name: `part ${i}.stp`, size: i })));
    const started = performance.now();
    expect(unpack(bytes, started).entries.at(-1)).toMatchObject({ name: 'part 199999.stp', size: 199_999 });
    expect(performance.now() - started).toBeLessThan(1000);
  });
});

describe('a folder that is read again', () => {
  const before = read('C:\\work', [{ name: 'a' }, { name: 'b' }, { name: 'c' }, { name: 'd' }]);
  it('keeps the very same list when nothing changed', () => {
    const next = read('C:\\work', [{ name: 'a' }, { name: 'b' }, { name: 'c' }, { name: 'd' }]);
    expect(withKept(before, next).entries).toBe(before.entries);
    expect(withKept(null, next)).toBe(next);
  });
  it('keeps the entries that did not change', () => {
    const next = withKept(before, read('C:\\work', [{ name: 'a' }, { name: 'aa' }, { name: 'c', size: 9 }, { name: 'd' }]));
    expect(next.entries.map((entry) => before.entries.indexOf(entry))).toEqual([0, -1, -1, 3]);
    expect(next.entries.map(({ name, size }) => [name, size])).toEqual([['a', 0], ['aa', 0], ['c', 9], ['d', 0]]);
  });
  it('sees that some are gone, or that the order is another one', () => {
    expect(withKept(before, read('C:\\work', [{ name: 'a' }, { name: 'b' }])).entries).toHaveLength(2);
    expect(withKept(before, read('C:\\work', [{ name: 'd' }, { name: 'c' }, { name: 'b' }, { name: 'a' }])).entries).toEqual([...before.entries].reverse());
  });
});
