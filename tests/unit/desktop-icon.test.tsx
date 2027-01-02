// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { IconCache, pixelsFor } from '../../desktop/src/icon/cache';
import { followed, hasToBeFollowed, mayBePackage } from '../../desktop/src/icon/follow';
import { iconOf, isPale, isShortcut, plainName } from '../../desktop/src/icon/kind';
import { showSystemIcons } from '../../desktop/src/icon/shown';
import { shownName } from '../../desktop/src/pane/cells';
import { NameField } from '../../desktop/src/pane/NameField';
import { Badge } from '../../desktop/src/Tile';

const app = vi.hoisted(() => ({ icon: vi.fn(), target: vi.fn(), isPackage: vi.fn(), fileEntry: vi.fn() }));
vi.mock('../../desktop/src/icon/api', () => ({ iconApi: app }));
vi.mock('../../desktop/src/api', () => ({ api: app, urlOf: () => '' }));

const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\desk\\${name}`, isFolder: false, size: 10, modified: 1000, ...more });
const file = (name: string) => ({ name, isFolder: false });
const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => {
  vi.useFakeTimers();
  app.icon.mockReset();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('which icon a file has', () => {
  it('asks programs and shortcuts themselves, and the system for what UniView does not know', () => {
    for (const name of ['setup.EXE', 'Chrome.lnk', 'page.url', 'services.msc']) expect(iconOf(file(name), false)).toBe('own');
    for (const name of ['a.dll', 'a.nobodyknows', 'noending', 'setup.rar']) expect(iconOf(file(name), false)).toBe('kind');
    for (const name of ['a.stp', 'a.pdf', 'a.txt', 'a.png', 'a.mp4', 'a.zip', 'a.ico']) expect(iconOf(file(name), false)).toBeNull();
    expect(iconOf({ name: 'folder.exe', isFolder: true }, false)).toBeNull();
  });
  it('takes the folders of programs on a Mac for programs', () => {
    expect(iconOf({ name: 'Notes.app', isFolder: true }, true)).toBe('own');
    expect(iconOf({ name: 'Notes.app', isFolder: true }, false)).toBeNull();
    expect(iconOf(file('setup.exe'), true)).toBe('kind');
  });
  it('makes only those pale that nothing can be done with', () => {
    expect(isPale(file('a.dll'))).toBe(true);
    expect(isPale(file('Chrome.lnk'))).toBe(false);
    expect(isPale(file('a.stp'))).toBe(false);
  });
});

describe('names of shortcuts', () => {
  it('are shown without their ending', () => {
    expect(plainName(file('Chrome.lnk'))).toBe('Chrome');
    expect(plainName(file('.lnk'))).toBe('.lnk');
    expect(plainName({ name: 'a.lnk', isFolder: true })).toBe('a.lnk');
    expect(isShortcut(file('a.stp'))).toBe(false);
    expect(shownName(entry('Version 2.5.lnk'), false)).toBe('Version 2.5');
    expect(shownName(entry('valve.stp'), true)).toBe('valve.stp');
    expect(shownName(entry('valve.stp'), false)).toBe('valve');
  });

  it('keep it when they are changed', () => {
    const onSave = vi.fn();
    const onEnd = vi.fn();
    render(<NameField entry={entry('Chrome.lnk')} naming={{ taken: () => ['Chrome.lnk', 'Other.lnk'], onSave, onEnd }} />);
    const field = screen.getByRole<HTMLInputElement>('textbox', { name: 'New name for Chrome' });
    expect(field.value).toBe('Chrome');
    expect(field.selectionEnd).toBe(6);
    fireEvent.change(field, { target: { value: '' } });
    expect(screen.getByRole('alert').textContent).toBe('Type a name.');
    fireEvent.change(field, { target: { value: 'other' } });
    expect(screen.getByRole('alert').textContent).toContain('already here');
    fireEvent.change(field, { target: { value: 'Browser' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ name: 'Chrome.lnk' }), 'Browser.lnk', false);
  });
});

describe('the cache', () => {
  const made = () => {
    const released: string[] = [];
    let count = 0;
    return { released, cache: new IconCache(() => `icon-${++count}`, (url) => released.push(url), 3) };
  };
  const bytes = () => Promise.resolve(new ArrayBuffer(1));
  const wanted = new AbortController().signal;

  it('asks once for all who want the same, and keeps it', async () => {
    const { cache } = made();
    const load = vi.fn(bytes);
    expect(cache.known('a')).toBeUndefined();
    expect(await Promise.all([cache.get('a', load, wanted), cache.get('a', load, wanted)])).toEqual(['icon-1', 'icon-1']);
    expect(await cache.get('a', load, wanted)).toBe('icon-1');
    expect(cache.known('a')).toBe('icon-1');
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('lets go of those that were not used for longest', async () => {
    const { cache, released } = made();
    for (const key of ['a', 'b', 'c']) await cache.get(key, bytes, wanted);
    cache.known('a');
    await cache.get('d', bytes, wanted);
    expect(released).toEqual(['icon-2']);
    expect(cache.known('b')).toBeUndefined();
    expect(cache.known('a')).toBe('icon-1');
  });

  it('asks for a few at a time, and not for what nobody waits for any more', async () => {
    const { cache } = made();
    const begun: string[] = [];
    const ends: (() => void)[] = [];
    const load = (key: string) => () => {
      begun.push(key);
      return new Promise<ArrayBuffer>((resolve) => ends.push(() => resolve(new ArrayBuffer(1))));
    };
    const gone = new AbortController();
    const first = ['a', 'b', 'c', 'd'].map((key) => cache.get(key, load(key), wanted));
    const left = cache.get('e', load('e'), gone.signal);
    const both = [cache.get('f', load('f'), gone.signal), cache.get('f', load('f'), wanted)];
    expect(begun).toEqual(['a', 'b', 'c', 'd']);
    gone.abort();
    expect(await left).toBeNull();
    ends.forEach((end) => end());
    await Promise.all(first);
    await wait(0);
    expect(begun).toEqual(['a', 'b', 'c', 'd', 'f']);
    ends.forEach((end) => end());
    expect((await Promise.all(both))[0]).toMatch(/^icon-/);
    expect(cache.known('e')).toBeUndefined();
  });

  it('asks again after a while for what had none', async () => {
    const { cache } = made();
    expect(await cache.get('a', () => Promise.reject(new Error('no')), wanted)).toBeNull();
    expect(await cache.get('b', () => Promise.resolve(new ArrayBuffer(0)), wanted)).toBeNull();
    expect(cache.known('a')).toBeNull();
    vi.advanceTimersByTime(61_000);
    expect(cache.known('a')).toBeUndefined();
    expect(await cache.get('a', bytes, wanted)).toBe('icon-1');
  });

  it('asks for icons as sharp as the screen', () => {
    expect([pixelsFor(20, 1), pixelsFor(20, 1.5), pixelsFor(20, 2), pixelsFor(96, 1), pixelsFor(96, 2), pixelsFor(96, 4)]).toEqual([20, 32, 40, 128, 256, 256]);
  });
});

describe('a badge', () => {
  beforeEach(() => {
    let count = 0;
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: () => `blob:${++count}`, revokeObjectURL: () => undefined }));
  });
  afterEach(() => showSystemIcons(true));

  it('is the sign of UniView until the icon has come', async () => {
    app.icon.mockResolvedValue(new ArrayBuffer(4));
    const one = entry('Tool.lnk');
    const { container } = render(<Badge name={one.name} isFolder={false} of={one} />);
    expect(container.textContent).toBe('lnk');
    expect(app.icon).not.toHaveBeenCalled();
    await wait(100);
    expect(app.icon).toHaveBeenCalledWith(one.path, 20);
    expect(container.querySelector('img')?.getAttribute('src')).toMatch(/^blob:/);
    expect(container.querySelector('.icon-arrow')).not.toBeNull();
    act(() => showSystemIcons(false));
    expect(container.textContent).toBe('lnk');
  });

  it('asks nothing for what only passes by, and only the kind of other files', async () => {
    app.icon.mockResolvedValue(new ArrayBuffer(4));
    const passing = render(<Badge name="a.qzx" isFolder={false} of={entry('a.qzx')} />);
    await wait(40);
    passing.unmount();
    await wait(200);
    expect(app.icon).not.toHaveBeenCalled();
    render(<><Badge name="a.qzx" isFolder={false} of={entry('a.qzx')} /><Badge name="b.QZX" isFolder={false} /><Badge name="a.stp" isFolder={false} /></>);
    await wait(100);
    expect(app.icon.mock.calls).toEqual([['file.qzx', 20]]);
  });

  it('stays the sign when there is no icon', async () => {
    app.icon.mockResolvedValue(new ArrayBuffer(0));
    const { container } = render(<Badge name="a.qqq" isFolder={false} />);
    await wait(100);
    expect(container.textContent).toBe('qqq');
  });
});

describe('opening shortcuts', () => {
  const targets: Record<string, unknown> = {
    'C:\\desk\\work.lnk': { path: 'D:\\Work', isFolder: true },
    'C:\\desk\\drive.lnk': { path: 'D:\\', isFolder: true },
    'C:\\desk\\valve.lnk': { path: 'D:\\Work\\valve.stp', isFolder: false },
    'C:\\desk\\tool.lnk': { path: 'D:\\tool.exe', isFolder: false },
    'C:\\desk\\gone.lnk': null,
  };
  beforeEach(() => {
    app.target.mockImplementation((path: string) => Promise.resolve(targets[path]));
    app.fileEntry.mockImplementation((path: string) => Promise.resolve(entry('valve.stp', { path })));
  });

  it('leads to folders and to files that UniView shows', async () => {
    const names = async (name: string, opensInViewer = true) => (await followed([entry(name)], opensInViewer)).map(({ path, isFolder }) => [path, isFolder]);
    expect(await names('work.lnk')).toEqual([['D:\\Work', true]]);
    expect(await names('drive.lnk')).toEqual([['D:\\', true]]);
    expect(await names('valve.lnk')).toEqual([['D:\\Work\\valve.stp', false]]);
    expect(await names('valve.lnk', false)).toEqual([['C:\\desk\\valve.lnk', false]]);
    expect(await names('tool.lnk')).toEqual([['C:\\desk\\tool.lnk', false]]);
    expect(await names('gone.lnk')).toEqual([['C:\\desk\\gone.lnk', false]]);
  });
  it('is only asked for shortcuts, and not for very many', () => {
    expect(hasToBeFollowed([entry('a.stp'), entry('b.url')])).toBe(false);
    expect(hasToBeFollowed([entry('a.stp'), entry('b.lnk')])).toBe(true);
    expect(hasToBeFollowed(Array.from({ length: 30 }, () => entry('b.lnk')))).toBe(false);
  });
});

describe('a folder that is one thing for a Mac', () => {
  const folder = (name: string): Entry => ({ ...entry(name), path: `/Applications/${name}`, isFolder: true });
  beforeEach(() => {
    app.isPackage.mockReset();
    app.isPackage.mockImplementation(async (path: string) => path.endsWith('.app'));
  });

  it('is opened as a file, and all others stay folders', async () => {
    const [notes, version, job] = await followed([folder('Notes.app'), folder('version 1.2'), folder('Job')], true, true);
    expect([notes.isFolder, version.isFolder, job.isFolder]).toEqual([false, true, true]);
    // Without an ending there is nothing to ask for.
    expect(app.isPackage.mock.calls.map(([path]) => path)).toEqual(['/Applications/Notes.app', '/Applications/version 1.2']);
  });
  it('stays a folder when the system does not answer', async () => {
    app.isPackage.mockRejectedValue(new Error('gone'));
    expect((await followed([folder('Notes.app')], true, true))[0].isFolder).toBe(true);
  });
  it('is only looked for on a Mac, and not on servers', () => {
    expect(mayBePackage(folder('Notes.app'), true)).toBe(true);
    expect(mayBePackage(folder('Notes.app'), false)).toBe(false);
    expect(mayBePackage({ ...folder('Notes.app'), isFolder: false }, true)).toBe(false);
    expect(mayBePackage({ ...folder('Notes.app'), path: 'ftp://server/Notes.app' }, true)).toBe(false);
    expect(mayBePackage(folder('.config'), true)).toBe(false);
  });
});
