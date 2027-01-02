import { describe, expect, it } from 'vitest';
import { grantedFolder, partKey, pickedFiles } from '../../src/renderers/model/shared/folder';

type Tree = { [name: string]: Tree | string };

/** A folder handle over plain objects, counting the folders it lists. */
function folder(name: string, tree: Tree, listed: string[] = []): Parameters<typeof grantedFolder>[0] {
  return {
    kind: 'directory',
    name,
    async *values() {
      listed.push(name);
      for (const [entry, value] of Object.entries(tree)) {
        if (typeof value === 'string')
          yield { kind: 'file' as const, name: entry, getFile: () => Promise.resolve(new File([value], entry)) };
        else yield folder(entry, value, listed);
      }
    },
    getDirectoryHandle: (entry) => Promise.resolve(folder(entry, tree[entry] as Tree, listed)),
    isSameEntry: () => Promise.resolve(false),
  };
}

const text = async (source: unknown) => (source instanceof File ? source.text() : null);

describe('part folders', () => {
  it('counts Creo versions as the plain name', () => {
    expect(partKey('C:\\work\\Bolt.PRT.12')).toEqual({ key: 'bolt.prt', version: 12 });
    expect(partKey('plate.ipt')).toEqual({ key: 'plate.ipt', version: Infinity });
  });

  it('finds parts beside the assembly before those in subfolders, and the newest version', async () => {
    const listed: string[] = [];
    const resolve = await grantedFolder(
      folder('job', {
        'top.asm.1': 'assembly',
        'bolt.prt.1': 'old bolt',
        'bolt.prt.3': 'new bolt',
        OldVersions: { 'plate.ipt': 'old plate' },
        'Plate.ipt': 'plate',
        parts: { 'nut.prt': 'nut' },
      }, listed),
    )();
    expect(await text(await resolve('BOLT.PRT', { path: 'BOLT.PRT' }))).toBe('new bolt');
    expect(await text(await resolve('plate.ipt', { path: 'plate.ipt' }))).toBe('plate');
    expect(listed).toEqual(['job']); // nothing below was needed yet
    expect(await text(await resolve('nut.prt', { path: 'nut.prt' }))).toBe('nut');
    expect(await resolve('missing.ipt', { path: 'missing.ipt' })).toBeNull();
  });

  it('finds parts among picked files, nearest to the top', async () => {
    const file = (name: string, path: string, body: string) => {
      const f = new File([body], name);
      Object.defineProperty(f, 'webkitRelativePath', { value: path });
      return f;
    };
    const resolve = await pickedFiles([
      file('a.ipt', 'job/old/a.ipt', 'deep'),
      file('a.ipt', 'job/a.ipt', 'top'),
    ])();
    expect(await text(await resolve('A.IPT', { path: 'A.IPT' }))).toBe('top');
    // The folders that the assembly names count more.
    expect(await text(await resolve('a.ipt', { path: 'C:\\work\\old\\a.ipt' }))).toBe('deep');
    expect(await text(await resolve('a.ipt', { path: 'C:\\new\\a.ipt' }))).toBe('top');
  });
});
