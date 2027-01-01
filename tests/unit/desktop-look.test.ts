// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { ArchiveLook, sumOf } from '../../desktop/src/look/ArchiveLook';
import { coloursOf, piecesOf } from '../../desktop/src/look/colours';
import { CompareLook } from '../../desktop/src/look/CompareLook';
import { changedPart, differenceOf } from '../../desktop/src/look/difference';
import { MediaLook } from '../../desktop/src/look/MediaLook';
import { compareContent, isSameBytes, MOST_COMPARED } from '../../desktop/src/look/sameBytes';
import { breaksOf, decode, findIn, linesOf, readText, textBetween, widestOf } from '../../desktop/src/look/text';
import { TextLook } from '../../desktop/src/look/TextLook';
import { rowAt } from '../../desktop/src/look/useLines';
import { clockOf, hasLines, isPicture, lookOf } from '../../desktop/src/look/what';
import { cellAt, cellsBetween, cellsInBox, stepFrom } from '../../desktop/src/pane/layout';
import { arrangeWall, isOnWall } from '../../desktop/src/pane/months';
import { inTurns } from '../../desktop/src/pane/photos';
import { layOutWall } from '../../desktop/src/pane/wall';
import { DEFAULTS, goodSettings } from '../../desktop/src/state/settings';
import type { Listing, ViewState } from '../../desktop/src/types';

const app = vi.hoisted(() => ({ listFolder: vi.fn(), openElsewhere: vi.fn() }));
vi.mock('../../desktop/src/api', () => ({ api: app, urlOf: ({ path }: { path: string }) => `http://127.0.0.1/${path}`, partsOf: () => () => null }));
// The viewer has tests of its own.
vi.mock('../../desktop/src/look/ViewerLook', async () => {
  const react = await import('react');
  return { ViewerLook: ({ entry }: { entry: Entry }) => react.createElement('p', null, `viewer: ${entry.name}`) };
});

const entry = (path: string, more: Partial<Entry> = {}): Entry => ({ name: path.split('/').pop()!, path, isFolder: false, size: 10, modified: 1000, ...more });
const bytes = (text: string) => new TextEncoder().encode(text);

/** The files that `fetch` gives. */
let files: Record<string, Uint8Array> = {};
beforeAll(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  );
});
beforeEach(() => {
  files = {};
  app.listFolder.mockReset();
  app.openElsewhere.mockReset().mockResolvedValue(undefined);
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string, { headers }: { headers?: Record<string, string> } = {}) => {
      const file = files[url.slice('http://127.0.0.1/'.length)] as Uint8Array | undefined;
      if (!file) return new Response(null, { status: 404 });
      const [, last] = /bytes=0-(\d+)/.exec(headers?.Range ?? '') ?? [];
      if (!last) return new Response(file.slice());
      if (!file.length) return new Response(null, { status: 416 });
      const part = file.slice(0, Number(last) + 1);
      return new Response(part, { status: 206, headers: { 'content-range': `bytes 0-${part.length - 1}/${file.length}` } });
    }),
  );
});
afterEach(cleanup);

describe('what shows a file', () => {
  it('gives the viewer what it knows, and the rest to its own part', () => {
    const looks = (...names: string[]) => names.map((name) => lookOf({ name, isFolder: false }));
    expect(looks('a.step', 'a.pdf', 'a.jpg', 'a.xml', 'a.json', 'bolt.prt.3', 'top.asm')).toEqual(Array(7).fill('viewer'));
    expect(looks('a.MP4', 'a.m4v', 'a.webm', 'a.mov', 'a.mkv', 'a.ogv')).toEqual(Array(6).fill('video'));
    expect(looks('a.mp3', 'a.wav', 'a.flac', 'a.m4a', 'a.aac', 'a.ogg', 'a.opus')).toEqual(Array(7).fill('sound'));
    const sources = 'rs js ts tsx jsx py c h cpp hpp cs java go rb php sh ps1 bat cmd sql toml css scss less vue svelte lua r m nc gcode cnc tap mpf ngc gbr'.split(' ');
    expect(sources.filter((ending) => lookOf({ name: `a.${ending}`, isFolder: false }) !== 'text')).toEqual([]);
    expect(looks('Makefile', 'Dockerfile', '.gitignore', '.bashrc', 'LICENSE', '.env.local')).toEqual(Array(6).fill('text'));
    expect(looks('a.zip', 'a.7z', 'a.tar', 'a.tgz', 'a.tar.gz')).toEqual(Array(5).fill('archive'));
    expect(looks('a.gz', 'a.exe', 'a', 'a.heic')).toEqual(Array(4).fill('facts'));
    expect(lookOf({ name: 'a.zip', isFolder: true })).toBe('folder');
  });
  it('knows what can be compared', () => {
    expect([isPicture('a.JPG'), isPicture('a.tif'), hasLines('a.rs'), hasLines('a.txt'), hasLines('a.step'), hasLines('a.pdf')]).toEqual([true, false, true, true, true, false]);
  });
  it('tells the time', () => expect([0, 65.9, 3723, NaN, Infinity].map(clockOf)).toEqual(['0:00', '1:05', '1:02:03', '0:00', '0:00']));
});

describe('the letters of a text', () => {
  it('are found by what the file says', () => {
    expect(decode(bytes('\ufeffä'))).toBe('ä');
    expect(decode(Uint8Array.from([0xff, 0xfe, 0xe4, 0]))).toBe('ä');
    expect(decode(Uint8Array.from([0xfe, 0xff, 0, 0xe4]))).toBe('ä');
    expect(decode(Uint8Array.from([0x80, 0xe4]))).toBe('€ä');
    expect(decode(new Uint8Array())).toBe('');
    expect(decode(Uint8Array.from([80, 75, 3, 4, 0, 0]))).toBeNull();
    expect(decode(Uint8Array.from({ length: 200 }, (_, i) => (i % 8) + 1))).toBeNull();
  });
  it('can be cut in the middle of one', () => {
    const cut = bytes('aä').slice(0, 2);
    expect([decode(cut, true), decode(cut)]).toEqual(['a', 'aÃ']);
  });
  it('make lines, whatever ends them', () => {
    expect(linesOf('a\r\nb\rc\n\nd\n')).toEqual(['a', 'b', 'c', '', 'd']);
    expect(linesOf('')).toEqual(['']);
  });
  it('are read up to a limit', async () => {
    files = { 'a.rs': bytes('one\ntwo\nthree'), empty: new Uint8Array(), 'b.rs': Uint8Array.from([1, 0, 2]) };
    const { signal } = new AbortController();
    expect(await readText(entry('a.rs'), signal)).toEqual({ lines: ['one', 'two', 'three'], isCut: false });
    expect(await readText(entry('a.rs'), signal, 5)).toEqual({ lines: ['one', 't'], isCut: true });
    expect(await readText(entry('empty'), signal)).toEqual({ lines: [''], isCut: false });
    expect(await readText(entry('b.rs'), signal)).toBeNull();
    await expect(readText(entry('gone'), signal)).rejects.toThrow('not there any more');
  });
  it('are copied from one place to another', () => {
    const lines = ['abc', 'def', 'ghi'];
    expect(textBetween(lines, { line: 0, at: 1 }, { line: 2, at: 2 })).toBe('bc\ndef\ngh');
    expect(textBetween(lines, { line: 1, at: 1 }, { line: 1, at: 2 })).toBe('e');
  });
  it('wrap by their width', () => {
    expect(breaksOf('abcdefg', 3)).toEqual([0, 3, 6]);
    expect([breaksOf('abc', 3), breaksOf('', 3)]).toEqual([[0], [0]]);
    expect(breaksOf('a\tbc', 5)).toEqual([0, 3]);
    expect(breaksOf('日本語', 4)).toEqual([0, 2]);
    expect(widestOf(['ab', 'a\tb', ''])).toBe(6);
  });
  it('are found again', () => {
    expect(findIn(['Bolt bolt', 'nut'], 'BOLT')).toEqual([
      { line: 0, from: 0, to: 4 },
      { line: 0, from: 5, to: 9 },
    ]);
    expect([findIn(['aaaa'], 'a', 2).length, findIn(['a'], '').length]).toEqual([2, 0]);
  });
  it('know the line at a place', () => {
    const starts = Float64Array.from([0, 10, 30, 40]);
    expect([0, 9, 10, 29, 35, 900].map((top) => rowAt(starts, top))).toEqual([0, 0, 1, 1, 2, 2]);
  });
});

describe('the colours of a text', () => {
  const shown = (name: string, ...lines: string[]) => {
    const colours = coloursOf(name);
    let state = 0;
    return lines.map((line) => {
      const { tokens, state: next } = colours(line, state);
      state = next;
      return tokens.map(({ from, to, part }) => `${part}:${line.slice(from, to)}`);
    });
  };
  it('tell comments, strings, numbers and words apart', () => {
    expect(shown('a.ts', "const a = 'x // y'; // 2")).toEqual([['word:const', "string:'x // y'", 'comment:// 2']]);
    expect(shown('a.py', 'def f(x1): return 0xff # no')).toEqual([['word:def', 'word:return', 'number:0xff', 'comment:# no']]);
    expect(shown('a.sql', "SELECT 1.5 -- it's")).toEqual([['word:SELECT', 'number:1.5', "comment:-- it's"]]);
    expect(shown('a.rs', "fn a<'b>() {}")).toEqual([['word:fn']]);
    expect(shown('a.c', '"a\\"b" x')).toEqual([['string:"a\\"b"']]);
  });
  it('go on over several lines', () => {
    expect(shown('a.c', 'int a; /* one', 'two */ int b;', 'c')).toEqual([['word:int', 'comment:/* one'], ['comment:two */', 'word:int'], []]);
    expect(shown('a.py', '"""a', '', 'b""" 1')).toEqual([['string:"""a'], [], ['string:b"""', 'number:1']]);
  });
  it('know the words of machines', () => {
    expect(shown('a.nc', 'N10 G01 X-10.5 Y.2 F200 (rough) M30 ; end')).toEqual([
      ['comment:N10', 'word:G01', 'name:X', 'number:-10.5', 'name:Y', 'number:.2', 'name:F', 'number:200', 'comment:(rough)', 'word:M30', 'comment:; end'],
    ]);
    expect(shown('a.mpf', 'R1=(R2+5)')[0]).not.toContain('comment:(R2+5)');
  });
  it('get to the end of any line', () => {
    for (const name of ['a.ts', 'a.nc', 'a.lua', 'a.xyz', 'a.xml', 'a.bat']) expect(() => shown(name, '"', "'\\", '/*', '[[', '(', '🙂 é 1e', '\u0000', '<!--')).not.toThrow();
  });
  it('are put together with what was found', () => {
    const line = 'const a';
    expect(piecesOf(line, 0, 7, [{ from: 0, to: 5, part: 'word' }], [{ from: 3, to: 7, found: 2 }])).toEqual([
      { text: 'con', part: 'word', found: undefined },
      { text: 'st', part: 'word', found: 2 },
      { text: ' a', part: undefined, found: 2 },
    ]);
    expect(piecesOf(line, 2, 5, [{ from: 0, to: 5, part: 'word' }]).map(({ text }) => text)).toEqual(['nst']);
    expect(piecesOf('', 0, 0, [])).toEqual([]);
  });
});

describe('what is different in two texts', () => {
  const rowsOf = (left: string, right: string) => differenceOf([...left], [...right]).rows.map(({ left: one, right: other, isSame }) => `${one === null ? '-' : left[one]}${isSame ? '=' : '|'}${other === null ? '-' : right[other]}`);
  it('is found line by line', () => {
    expect(rowsOf('abc', 'abc')).toEqual(['a=a', 'b=b', 'c=c']);
    expect(rowsOf('abcd', 'axcd')).toEqual(['a=a', 'b|x', 'c=c', 'd=d']);
    expect(rowsOf('abd', 'abcd')).toEqual(['a=a', 'b=b', '-|c', 'd=d']);
    expect(rowsOf('', 'a')).toEqual(['-|a']);
    expect(differenceOf([...'a1b2c'], [...'a3b4c']).changes).toEqual([1, 3]);
    expect(differenceOf([], [])).toEqual({ rows: [], changes: [], isRough: false });
  });
  it('is as short as it can be, and leaves no line out', () => {
    let seed = 7;
    const random = (below: number) => (seed = (seed * 48271) % 2147483647) % below;
    for (let round = 0; round < 300; round++) {
      const [left, right] = [0, 1].map(() => Array.from({ length: random(14) }, () => 'abcd'[random(4)]));
      const { rows } = differenceOf(left, right);
      expect(rows.flatMap((row) => (row.left === null ? [] : [row.left]))).toEqual([...left.keys()]);
      expect(rows.flatMap((row) => (row.right === null ? [] : [row.right]))).toEqual([...right.keys()]);
      const same = rows.filter(({ isSame }) => isSame);
      expect(same.every((row) => left[row.left!] === right[row.right!])).toBe(true);
      // The longest list of lines that both have, found in the slow way.
      const longest = Array.from({ length: left.length + 1 }, () => Array<number>(right.length + 1).fill(0));
      for (let i = left.length - 1; i >= 0; i--) for (let j = right.length - 1; j >= 0; j--) longest[i][j] = left[i] === right[j] ? longest[i + 1][j + 1] + 1 : Math.max(longest[i + 1][j], longest[i][j + 1]);
      expect(same.length).toBe(longest[0][0]);
    }
  });
  it('gives up when they have little in common', () => {
    const lines = (mark: string) => ['same', ...Array.from({ length: 2000 }, (_, i) => `${mark}${i}`), 'end'];
    const { rows, changes, isRough } = differenceOf(lines('a'), lines('b'));
    expect([rows.length, changes, isRough]).toEqual([2002, [1], true]);
  });
  it('is shown inside of a line', () => {
    expect(changedPart('G1 X10', 'G1 X25')).toEqual({ from: 4, to: 6 });
    expect(changedPart('aa', 'aaa')).toEqual({ from: 2, to: 2 });
  });
});

describe('the content of two files', () => {
  it('is compared byte by byte', async () => {
    const buffer = (...list: number[]) => Uint8Array.from(list).buffer;
    expect(isSameBytes(buffer(1, 2, 3, 4, 5), buffer(1, 2, 3, 4, 5))).toBe(true);
    expect(isSameBytes(buffer(1, 2, 3, 4, 5), buffer(1, 2, 3, 4, 6))).toBe(false);
    expect(isSameBytes(buffer(1, 2, 3, 4, 5), buffer(1, 9, 3, 4, 5))).toBe(false);
    files = { a: bytes('0123456789'), b: bytes('0123456789'), c: bytes('012345678x') };
    const { signal } = new AbortController();
    const compare = (one: Partial<Entry>, other: Partial<Entry>, names = ['a', 'b']) => compareContent([entry(names[0], one), entry(names[1], other)], signal);
    expect([await compare({}, {}), await compare({}, {}, ['a', 'c'])]).toEqual(['same', 'different']);
    vi.mocked(fetch).mockClear();
    expect([await compare({ size: 1 }, {}), await compare({ size: MOST_COMPARED + 1 }, { size: MOST_COMPARED + 1 }), await compare({ isFolder: true }, {})]).toEqual(['different', 'too-large', 'unknown']);
    expect(fetch).not.toHaveBeenCalled();
  });
});

describe('the wall of pictures', () => {
  const plan = { width: 1024, height: 200, space: 6, heading: 30, gap: 20, edge: 12, cards: { key: 'folders', width: 200, height: 40 } };
  const group = (key: string, length: number, label = '') => ({ key, label, entries: { length } });
  const shapes = [1.5, 0.66, 1.33, 1.78, 0.75, 3, 1];
  const shapeOf = (index: number) => shapes[index % shapes.length];
  const wall = layOutWall([group('folders', 7, 'Folders'), group('a', 40, 'May'), group('none', 0), group('b', 3, 'April')], { ...plan, shapeOf });

  it('fills each line, near the wanted height, in true proportions', () => {
    const { lines, widths, lefts } = wall.wall!;
    expect(lines[0]).toEqual({ from: 0, count: 4, top: 42, height: 40 });
    const ofPictures = lines.filter(({ from }) => from >= 7);
    for (const { from, count, height } of ofPictures) {
      for (let i = from; i < from + count; i++) expect(widths[i] / height).toBeCloseTo(shapeOf(i), 5);
      const right = lefts[from + count - 1] + widths[from + count - 1];
      const isLast = from + count === 47 || from + count === 50;
      if (!isLast) {
        expect(right).toBeCloseTo(1012, 3);
        expect(height).toBeGreaterThan(120);
        expect(height).toBeLessThan(330);
      } else expect(right).toBeLessThanOrEqual(1012.001);
    }
    expect(lines.flatMap(({ from, count }) => Array.from({ length: count }, (_, i) => from + i))).toEqual(Array.from({ length: 50 }, (_, i) => i));
  });
  it('says where everything is', () => {
    expect(wall.blocks.map(({ label, from, count }) => [label, from, count])).toEqual([
      ['Folders', 0, 7],
      ['May', 7, 40],
      ['April', 47, 3],
    ]);
    const [folders, may, april] = wall.blocks;
    expect([may.start - folders.end, april.start - may.end, wall.length - april.end]).toEqual([20, 20, 12]);
    expect(cellAt(wall, 5)).toEqual({ left: 218, top: 88, width: 200, height: 40 });
    expect([cellAt(wall, 50), cellAt(wall, -1)]).toEqual([null, null]);
    expect(cellsBetween(wall, 0, wall.length).map(({ from, to }) => [from, to])).toEqual([[0, 7], [7, 47], [47, 50]]);
    expect(cellsBetween(wall, 43, 60)).toEqual([{ block: folders, from: 0, to: 4 }]);
    const { left, top } = cellAt(wall, 9)!;
    expect(cellsInBox(wall, { left: left + 1, top: top + 1, width: 2, height: 2 })).toEqual([9]);
    expect(cellsInBox(wall, { left: 0, top: 0, width: 1024, height: wall.length })).toHaveLength(50);
  });
  it('goes on with the keys', () => {
    const step = (from: number, key: string, page = 500) => stepFrom(wall, from, key, page)!;
    expect([step(0, 'ArrowRight'), step(0, 'ArrowLeft'), step(49, 'ArrowRight'), step(3, 'Home'), step(3, 'End'), stepFrom(wall, 3, 'x', 1)]).toEqual([1, 0, 49, 0, 49, null]);
    expect([step(1, 'ArrowDown'), step(5, 'ArrowUp'), step(0, 'ArrowUp'), step(49, 'ArrowDown')]).toEqual([5, 1, 0, 49]);
    const below = cellAt(wall, step(7, 'ArrowDown'))!;
    expect([below.top > cellAt(wall, 7)!.top, below.left]).toEqual([true, 12]);
    expect(cellAt(wall, step(7, 'PageDown', 100))!.top).toBe(below.top);
    expect(step(7, 'PageDown', 1e6)).toBeGreaterThan(46);
  });
  it('has room for a view without a width, and for one very wide picture', () => {
    expect(layOutWall([group('a', 3)], { ...plan, width: 0, shapeOf }).blocks).toHaveLength(1);
    const { lines } = layOutWall([group('a', 2)], { ...plan, width: 400, shapeOf: () => 50 }).wall!;
    expect(lines.map(({ count, height }) => [count, Math.round(height)])).toEqual([[1, 118], [1, 118]]);
  });
  it('is quick with very many', () => {
    const started = performance.now();
    layOutWall([group('a', 100_000)], { ...plan, shapeOf });
    expect(performance.now() - started).toBeLessThan(500);
  });

  const at = (year: number, month: number) => new Date(year, month - 1, 10).getTime();
  const VIEW: ViewState = { view: 'photos', sort: 'name', isReversed: false, group: 'none', gridSize: 'medium' };
  const all = [entry('a.jpg', { modified: at(2026, 5) }), entry('b', { isFolder: true }), entry('c.mp4', { modified: at(2026, 6) }), entry('d.step'), entry('e.png', { modified: at(2026, 5) })];
  const sections = (more: Partial<ViewState>) => arrangeWall(all, { ...VIEW, ...more }, { ...DEFAULTS, showsOthers: false }).map(({ label, entries }) => [label, entries.map(({ name }) => name)]);
  it('has folders first, and months when it is grouped by time', () => {
    expect(all.filter(isOnWall).map(({ name }) => name)).toEqual(['a.jpg', 'b', 'c.mp4', 'e.png']);
    expect(sections({})).toEqual([['', ['b']], ['', ['a.jpg', 'c.mp4', 'e.png']]]);
    expect(sections({ group: 'modified' })).toEqual([['Folders', ['b']], ['June 2026', ['c.mp4']], ['May 2026', ['a.jpg', 'e.png']]]);
    expect(sections({ group: 'modified', sort: 'modified', isReversed: true }).map(([label]) => label)).toEqual(['Folders', 'May 2026', 'June 2026']);
    expect(sections({ group: 'kind' })).toEqual([['Folders', ['b']], ['Picture', ['a.jpg', 'e.png']], ['Video', ['c.mp4']]]);
    expect(arrangeWall([], { ...VIEW, group: 'modified' }, DEFAULTS)).toEqual([]);
  });
  it('can be kept as the view of a folder', () => expect(goodSettings({ view: 'photos' }).view).toBe('photos'));

  it('loads only some at once, the last one asked for first', async () => {
    const inTurn = inTurns(2);
    const begun: number[] = [];
    const ends: (() => void)[] = [];
    const stop = new AbortController();
    const never = new AbortController();
    const ask = (number: number, signal = never.signal) => inTurn(() => new Promise<void>((resolve) => (begun.push(number), ends.push(resolve))), signal);
    const all = [ask(1), ask(2), ask(3), ask(4, stop.signal).catch(() => 'left'), ask(5)];
    expect(begun).toEqual([1, 2]);
    stop.abort();
    ends[0]();
    await all[0];
    await vi.waitFor(() => expect(begun).toEqual([1, 2, 5]));
    expect(await all[3]).toBe('left');
    ends[1]();
    await vi.waitFor(() => expect(begun).toEqual([1, 2, 5, 3]));
    await expect(ask(6, stop.signal)).rejects.toThrow();
  });
});

describe('the parts of the quick look', () => {
  const settle = () => act(async () => void (await new Promise((done) => setTimeout(done, 20))));

  it('show source code with its lines', async () => {
    files = { 'a.rs': bytes('fn main() {\n  // hello\n}') };
    const { container } = render(createElement(TextLook, { entry: entry('a.rs'), theme: 'light' }));
    await settle();
    expect([...container.querySelectorAll('code')].map((line) => line.textContent)).toEqual(['fn main() {', '  // hello', '}']);
    expect(container.querySelector('[data-part="comment"]')?.textContent).toBe('// hello');
    const copied = { setData: vi.fn() };
    fireEvent.keyDown(container.querySelector('.text-box')!, { key: 'a', ctrlKey: true });
    fireEvent.copy(container.querySelector('.text-box')!, { clipboardData: copied });
    expect(copied.setData).toHaveBeenCalledWith('text/plain', 'fn main() {\n  // hello\n}');
    fireEvent.keyDown(window, { key: 'f', ctrlKey: true });
    fireEvent.change(screen.getByLabelText('Find in the text'), { target: { value: 'HELLO' } });
    expect(container.querySelector('mark[data-current]')?.textContent).toBe('hello');
    expect(screen.getByText('1 of 1')).toBeTruthy();
  });

  it('copy a selection from where it begins to where it ends', async () => {
    files = { 'a.rs': bytes('let a = 1;\nlet b = 2;') };
    const { container } = render(createElement(TextLook, { entry: entry('a.rs'), theme: 'light' }));
    await settle();
    const [first, second] = [...container.querySelectorAll('code')];
    const lastText = (element: Element) => {
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
      let last: Node = element;
      while (walker.nextNode()) last = walker.currentNode;
      return last;
    };
    // From behind, as with the pointer going up.
    act(() => {
      document.getSelection()!.setBaseAndExtent(lastText(second), 1, lastText(first), 0);
      document.dispatchEvent(new Event('selectionchange'));
    });
    const copied = { setData: vi.fn() };
    fireEvent.copy(container.querySelector('.text-box')!, { clipboardData: copied });
    expect(copied.setData).toHaveBeenCalledWith('text/plain', ';\nlet b = 2;');
  });

  it('say what is known of a file that is no text', async () => {
    files = { 'a.nc': Uint8Array.from([1, 0, 0, 2]) };
    render(createElement(TextLook, { entry: entry('a.nc'), theme: 'light' }));
    await settle();
    expect(screen.getByText('This file has no text that could be shown.')).toBeTruthy();
    expect(screen.getByText('CNC program')).toBeTruthy();
  });

  const listing = (path: string, entries: Entry[]): Listing => ({ path, parent: null, entries, isCut: false, isArchive: true, readMs: 1, totalMs: 1 });
  it('go into the folders of an archive and out again', async () => {
    app.listFolder.mockImplementation(async (path: string) =>
      path === 'a.zip' ? listing(path, [entry('a.zip/b.txt', { size: 2000 }), entry('a.zip/sub', { isFolder: true })]) : listing(path, [entry('a.zip/sub/c.txt')]),
    );
    const { container } = render(createElement(ArchiveLook, { entry: entry('a.zip'), theme: 'light' }));
    await settle();
    const names = () => [...container.querySelectorAll('.inside-name')].map((name) => name.textContent);
    expect(names()).toEqual(['sub', 'b.txt']);
    expect(screen.getByText('1 folder · 1 file · 2.0 KB')).toBeTruthy();
    fireEvent.click(screen.getByText('sub'));
    await settle();
    expect(names()).toEqual(['c.txt']);
    fireEvent.click(screen.getByLabelText('Back out'));
    await settle();
    expect(names()).toEqual(['sub', 'b.txt']);
    expect(sumOf({ entries: [], isCut: false })).toBe('Nothing in here');
  });
  it('say when an archive cannot be opened', async () => {
    app.listFolder.mockRejectedValue('It is damaged.');
    render(createElement(ArchiveLook, { entry: entry('a.7z'), theme: 'light' }));
    await settle();
    expect(screen.getByText(/cannot be shown\. It is damaged\./)).toBeTruthy();
  });

  it('play a video, and let go of it', () => {
    const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue();
    const pause = vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => undefined);
    const load = vi.spyOn(HTMLMediaElement.prototype, 'load').mockImplementation(() => undefined);
    const { container, unmount } = render(createElement(MediaLook, { entry: entry('a.mp4') }));
    const video = container.querySelector('video')!;
    expect([play.mock.calls.length, video.src]).toEqual([1, 'http://127.0.0.1/a.mp4']);
    fireEvent.keyDown(container.querySelector('.media')!, { key: 'k' });
    expect(play).toHaveBeenCalledTimes(2);
    expect(fireEvent.keyDown(container.querySelector('.media')!, { key: ' ' })).toBe(true);
    fireEvent.error(video);
    fireEvent.click(screen.getByText('Open with its usual program'));
    expect(app.openElsewhere).toHaveBeenCalledWith('a.mp4');
    unmount();
    expect([pause.mock.calls.length, load.mock.calls.length, video.hasAttribute('src')]).toEqual([1, 1, false]);
    play.mockClear();
    render(createElement(MediaLook, { entry: entry('a.mp4'), isSmall: true }));
    expect(play).not.toHaveBeenCalled();
  });

  it('compare two texts, and say what else is not the same', async () => {
    files = { 'a.txt': bytes('one\ntwo'), 'b.txt': bytes('one\ntoo') };
    const { container } = render(createElement(CompareLook, { pair: [entry('a.txt', { size: 7 }), entry('b.txt', { size: 7, modified: 2000 })], theme: 'light' }));
    await settle();
    expect(screen.getByText('1 difference')).toBeTruthy();
    expect([...container.querySelectorAll('mark')].map((mark) => mark.textContent)).toEqual(['w', 'o']);
    expect(screen.getByText('Different content')).toBeTruthy();
    expect(screen.getByText('The right one is newer')).toBeTruthy();
    expect([...container.querySelectorAll('tr[data-other] th')].map((name) => name.textContent)).toEqual(['Name', 'Changed']);
    fireEvent.click(screen.getByText('Side by side'));
    expect(screen.getByText('viewer: b.txt')).toBeTruthy();
  });
  it('lay two pictures over each other', async () => {
    files = { 'a.png': bytes('x'), 'b.png': bytes('x') };
    const { container } = render(createElement(CompareLook, { pair: [entry('a.png', { size: 1 }), entry('b.png', { size: 1 })], theme: 'light' }));
    await settle();
    expect(screen.getByText('Same content')).toBeTruthy();
    fireEvent.click(screen.getByText('Over each other'));
    expect(container.querySelectorAll('.over img')).toHaveLength(2);
  });
});
