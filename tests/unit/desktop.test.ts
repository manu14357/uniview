import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { canShow, extensionOf, formatSize, kindOf } from '../../desktop/src/kinds';
import { inOrder, type BrowserSettings } from '../../desktop/src/order';
import { folderOf } from '../../desktop/src/paths';
import { ACCEPTED_EXTENSIONS, formatFamily, formatFromName } from '../../src/core/formats';

const root = join(import.meta.dirname, '../../desktop/src-tauri');
const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\work\\${name}`, isFolder: false, size: 1, modified: 1, ...more });

describe('the kinds of files in the desktop app', () => {
  it('knows each that the viewer opens', () => {
    const unknown = ACCEPTED_EXTENSIONS.filter((extension) => kindOf(`a${extension}`).group === 'other');
    expect(unknown).toEqual([]);
    const isModel = (name: string) => formatFamily(formatFromName(name)!) === 'model';
    for (const extension of ACCEPTED_EXTENSIONS) expect([extension, kindOf(`a${extension}`).group === 'model']).toEqual([extension, isModel(`a${extension}`)]);
  });

  it('offers the system the same ones', () => {
    const listed = readFileSync(join(root, 'extensions.txt'), 'utf8').trim().split(/\r?\n/);
    expect(listed).toEqual([...ACCEPTED_EXTENSIONS].sort());
    const { bundle } = JSON.parse(readFileSync(join(root, 'tauri.macos.conf.json'), 'utf8')) as { bundle: { fileAssociations: { ext: string[]; name?: string; rank: string }[] } };
    expect(bundle.fileAssociations.flatMap(({ ext }) => ext.map((extension) => `.${extension}`)).sort()).toEqual(listed);
    // Each by itself and without a name: the Finder shows the ending as the type of a file.
    expect(bundle.fileAssociations.filter(({ ext, name }) => name || ext.length !== 1)).toEqual([]);
    // Never in place of the usual program of a file.
    expect(new Set(bundle.fileAssociations.map(({ rank }) => rank))).toEqual(new Set(['Alternate']));
  });

  it('takes versions of Creo for what they are', () => {
    expect(extensionOf('bolt.prt.12')).toBe('prt');
    expect(canShow('bolt.PRT.3')).toBe(true);
    expect(canShow('setup.exe')).toBe(false);
    expect(extensionOf('Makefile')).toBe('');
  });

  it('writes sizes', () => expect([0, 999, 1500, 48_000_000, 1.47e9].map(formatSize)).toEqual(['0 B', '999 B', '1.5 KB', '48 MB', '1.5 GB']));
});

describe('the order of files in the desktop app', () => {
  const settings: BrowserSettings = { layout: 'grid', sort: 'name', isReversed: false, showsAll: false, hasDetails: true };
  const all = [entry('part 10.ipt', { size: 5 }), entry('Part 9.ipt', { modified: 9 }), entry('notes.xyz'), entry('Zoo', { isFolder: true }), entry('a.pdf', { size: 9 })];
  const names = (change: Partial<BrowserSettings>) => inOrder(all, { ...settings, ...change }).map(({ name }) => name);
  it('has folders first, and numbers by their value', () => {
    expect(names({})).toEqual(['Zoo', 'a.pdf', 'Part 9.ipt', 'part 10.ipt']);
    expect(names({ isReversed: true })).toEqual(['Zoo', 'part 10.ipt', 'Part 9.ipt', 'a.pdf']);
    expect(names({ sort: 'size' })).toEqual(['Zoo', 'a.pdf', 'part 10.ipt', 'Part 9.ipt']);
    expect(names({ sort: 'modified', showsAll: true })).toEqual(['Zoo', 'Part 9.ipt', 'a.pdf', 'notes.xyz', 'part 10.ipt']);
  });
});

it('knows the folder of a file', () => {
  expect(folderOf(entry('a.pdf'))).toBe('C:\\work');
  expect(folderOf(entry('a.pdf', { path: 'C:\\a.pdf' }))).toBe('C:\\');
  expect(folderOf(entry('a.pdf', { path: '/a.pdf' }))).toBe('/');
  expect(folderOf(entry('a.pdf', { path: '/Users/ada/a.pdf' }))).toBe('/Users/ada');
  expect(folderOf(entry('a.pdf', { path: '\\\\server\\work\\a.pdf' }))).toBe('\\\\server\\work');
});

it('has links to the installers under the names that the workflow gives them', () => {
  const read = (path: string) => readFileSync(join(root, '../..', path), 'utf8');
  const made = [...read('.github/workflows/desktop.yml').matchAll(/, file: ([^\s,]+)/g)].map(([, name]) => name).sort();
  expect(made).toEqual(['UniView-Windows-Setup.exe', 'UniView-macOS.dmg']);
  for (const page of ['docs/index.html', 'README.md']) {
    const linked = [...read(page).matchAll(/\/releases\/latest\/download\/([^")]+)/g)].map(([, name]) => name);
    expect([page, [...new Set(linked)].sort()]).toEqual([page, made]);
  }
  // Installed apps ask the same release for updates.
  const { plugins } = JSON.parse(read('desktop/src-tauri/tauri.conf.json')) as { plugins: { updater: { endpoints: string[] } } };
  expect(plugins.updater.endpoints).toEqual(['https://github.com/manu14357/uniview/releases/latest/download/latest.json']);
  // Only then does the latest release have them.
  expect(read('.github/workflows/release.yml')).toContain('--latest=false');
});
