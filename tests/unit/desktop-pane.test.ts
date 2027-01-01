import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { chosenWidth, isDescending, isFilling, movedColumn, switchedColumn, templateOf } from '../../desktop/src/pane/columns';
import { childToward, cleaned, isSamePlace, leftOut, stepsOf, typedPieces } from '../../desktop/src/pane/crumbs';
import { cellAt, cellsBetween, cellsInBox, layOut, stepFrom, type Flow } from '../../desktop/src/pane/layout';
import { findByLetters } from '../../desktop/src/pane/letters';
import { fits, isEnough, valueOf, withValue } from '../../desktop/src/pane/searchWords';
import { parseSearch } from '../../desktop/src/state/filter';
import { DEFAULTS } from '../../desktop/src/state/settings';

const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\work\\${name}`, isFolder: false, size: 1, modified: 1, ...more });
const group = (label: string, length: number) => ({ key: label, label, entries: { length } });

const GRID: Flow = { isDown: true, across: 3, width: 100, height: 50, heading: 20, gap: 10, edge: 5, side: 4 };
const ROWS: Flow = { ...GRID, across: 1, width: 0 };
const LIST: Flow = { ...GRID, isDown: false };

describe('where the files of a view are', () => {
  it('puts lines below each other, with headings above groups', () => {
    const layout = layOut([group('A', 4), group('none', 0), group('B', 2)], GRID);
    expect(layout.blocks.map(({ label, from, start, body, end }) => [label, from, start, body, end])).toEqual([
      ['A', 0, 5, 25, 125],
      ['B', 4, 135, 155, 205],
    ]);
    expect(layout.length).toBe(210);
    expect(cellAt(layout, 3)).toEqual({ left: 4, top: 75, width: 100, height: 50 });
    expect(cellAt(layout, 5)).toEqual({ left: 104, top: 155, width: 100, height: 50 });
    expect([cellAt(layout, 6), cellAt(layout, -1)]).toEqual([null, null]);
  });

  it('puts columns beside each other, all below the headings', () => {
    const layout = layOut([group('A', 4), group('B', 2)], LIST);
    expect(cellAt(layout, 3)).toEqual({ left: 105, top: 24, width: 100, height: 50 });
    expect(cellAt(layout, 4)).toEqual({ left: 215, top: 24, width: 100, height: 50 });
    expect(cellAt(layOut([group('', 4)], LIST), 1)?.top).toBe(54);
  });

  it('knows what is on the screen', () => {
    const layout = layOut([group('', 100_000)], ROWS);
    const [{ from, to }] = cellsBetween(layout, 50_000, 50_500);
    expect([from, to]).toEqual([999, 1010]);
    expect(cellsBetween(layOut([group('A', 4), group('B', 2)], GRID), 130, 140).map(({ block, from: first, to: last }) => [block.label, first, last])).toEqual([['B', 4, 4]]);
    expect(cellsBetween(layOut([], GRID), 0, 500)).toEqual([]);
  });

  it('finds what a drawn box touches', () => {
    const grid = layOut([group('', 8)], GRID);
    expect(cellsInBox(grid, { left: 110, top: 10, width: 120, height: 60 })).toEqual([1, 2, 4, 5]);
    expect(cellsInBox(grid, { left: 210, top: 106, width: 5, height: 5 })).toEqual([]);
    expect(cellsInBox(layOut([group('', 8)], ROWS), { left: 500, top: 60, width: 5, height: 60 })).toEqual([1, 2]);
    expect(cellsInBox(layOut([group('', 8)], LIST), { left: 0, top: 60, width: 150, height: 10 })).toEqual([1, 4]);
  });

  it('goes on with the keys, also into the next group', () => {
    const grid = layOut([group('A', 5), group('B', 2)], GRID);
    const go = (from: number, key: string) => stepFrom(grid, from, key, 120);
    expect([go(1, 'ArrowDown'), go(2, 'ArrowDown'), go(4, 'ArrowDown'), go(5, 'ArrowDown')]).toEqual([4, 4, 6, 5]);
    expect([go(6, 'ArrowUp'), go(4, 'ArrowUp'), go(0, 'ArrowUp')]).toEqual([4, 1, 0]);
    expect([go(4, 'ArrowRight'), go(0, 'ArrowLeft'), go(3, 'Home'), go(0, 'End'), go(0, 'x')]).toEqual([5, 0, 0, 6, null]);
    const rows = layOut([group('', 100)], ROWS);
    expect([stepFrom(rows, 3, 'ArrowRight', 500), stepFrom(rows, 3, 'PageDown', 500), stepFrom(rows, 3, 'PageUp', 500)]).toEqual([null, 12, 0]);
    const list = layOut([group('', 9)], LIST);
    expect([stepFrom(list, 1, 'ArrowRight', 300), stepFrom(list, 1, 'ArrowDown', 300)]).toEqual([4, 2]);
    expect(stepFrom(layOut([], GRID), 0, 'End', 100)).toBe(null);
  });
});

describe('the path above the files', () => {
  it('has a step for each folder', () => {
    const paths = (path: string, separator = '\\') => stepsOf(path, separator).map((step) => step.path);
    expect(paths('C:\\work\\a')).toEqual(['C:\\', 'C:\\work', 'C:\\work\\a']);
    expect(stepsOf('\\\\server\\work\\a', '\\')).toEqual([
      { name: '\\\\server\\work', path: '\\\\server\\work' },
      { name: 'a', path: '\\\\server\\work\\a' },
    ]);
    expect(paths('/Users/ada', '/')).toEqual(['/', '/Users', '/Users/ada']);
  });

  it('leaves out the middle when it is narrow', () => {
    expect(leftOut([50, 50, 50, 50], 200, 20)).toEqual([0, 0]);
    expect(leftOut([50, 50, 50, 50], 180, 20)).toEqual([1, 2]);
    expect(leftOut([50, 50, 50, 50], 130, 20)).toEqual([1, 3]);
    expect(leftOut([50, 50, 50, 50], 60, 20)).toEqual([0, 3]);
  });

  it('knows the folder of what is typed', () => {
    expect(typedPieces('C:\\wor', '\\')).toEqual({ folder: 'C:\\', begun: 'wor' });
    expect(typedPieces('"c:/work/a', '\\')).toEqual({ folder: 'c:\\work', begun: 'a' });
    expect(typedPieces('\\\\server\\work\\', '\\')).toEqual({ folder: '\\\\server\\work', begun: '' });
    expect(typedPieces('\\\\server\\wo', '\\')).toBe(null);
    expect(typedPieces('work', '\\')).toBe(null);
    expect(typedPieces('/Us', '/')).toEqual({ folder: '/', begun: 'Us' });
    expect(cleaned(' "C:\\a b" ')).toBe('C:\\a b');
  });

  it('finds the way down again', () => {
    expect(childToward('C:\\', 'C:\\work\\a\\b', '\\')).toBe('C:\\work');
    expect(childToward('C:\\work', 'c:\\Work\\a', '\\')).toBe('c:\\Work\\a');
    expect(childToward('C:\\work', 'C:\\workshop', '\\')).toBe(null);
    expect(childToward('C:\\work', 'C:\\work', '\\')).toBe(null);
    expect([isSamePlace('C:\\Work\\', 'c:\\work'), isSamePlace('/', '/a')]).toEqual([true, false]);
  });
});

describe('the columns', () => {
  const { columnWidths } = DEFAULTS;
  it('give the name what the others leave, until it has a width', () => {
    expect(templateOf(['size'], columnWidths)).toEqual({ template: 'minmax(180px, 1fr) 90px', least: 180 + 90 + 12 + 36 });
    expect(templateOf(['size'], { ...columnWidths, name: 400 }).template).toBe('400px 90px');
    expect(isFilling({ ...columnWidths, name: chosenWidth('name', columnWidths.name) })).toBe(false);
    expect([chosenWidth('size', 2), chosenWidth('size', 90.4)]).toEqual([48, 90]);
  });
  it('can be moved and switched', () => {
    expect(movedColumn(['modified', 'kind', 'size'], 'size', 0)).toEqual(['size', 'modified', 'kind']);
    expect(switchedColumn(['modified', 'kind'], 'created')).toEqual(['modified', 'created', 'kind']);
    expect(switchedColumn(['modified', 'kind'], 'size')).toEqual(['modified', 'kind', 'size']);
    expect(switchedColumn(['modified', 'kind'], 'kind')).toEqual(['modified']);
  });
  it('say which way they are sorted', () => expect([isDescending('name', false), isDescending('size', false), isDescending('size', true)]).toEqual([false, true, false]));
});

it('goes to a name by its first letters', () => {
  const order = ['Axle', 'bolt', 'Bracket', 'cover'].map((name) => entry(name));
  expect(findByLetters(order, -1, 'b')).toBe(1);
  expect(findByLetters(order, 1, 'b')).toBe(2);
  expect(findByLetters(order, 1, 'br')).toBe(2);
  expect(findByLetters(order, 2, 'bb')).toBe(1);
  expect(findByLetters(order, 0, 'x')).toBe(-1);
  expect(findByLetters([], -1, 'a')).toBe(-1);
});

describe('the search of a folder', () => {
  it('writes conditions into the field', () => {
    expect(withValue('bolt', 'kind', 'model')).toBe('bolt kind:model');
    expect(withValue('kind:model bolt size:>10mb', 'kind', 'image')).toBe('bolt size:>10mb kind:image');
    expect(withValue('bolt kind:model', 'kind', '')).toBe('bolt');
    expect([valueOf('a size:>10MB', 'size'), valueOf('a', 'size')]).toEqual(['>10mb', '']);
  });
  it('finds the same as the one below it', () => {
    const all = [entry('bolts', { isFolder: true }), entry('bolt.stp', { size: 20e6 }), entry('bolt.pdf', { size: 5 }), entry('nut.stp')];
    const names = (text: string) => all.filter(fits(parseSearch(text))).map(({ name }) => name);
    expect(names('BOLT')).toEqual(['bolts', 'bolt.stp', 'bolt.pdf']);
    expect(names('kind:model')).toEqual(['bolt.stp', 'nut.stp']);
    expect(names('kind:folder')).toEqual(['bolts']);
    expect(names('bolt size:>10mb')).toEqual(['bolt.stp']);
    expect(names('date:today')).toEqual([]);
    expect([isEnough(parseSearch('b')), isEnough(parseSearch('bo')), isEnough(parseSearch('kind:image'))]).toEqual([false, true, true]);
  });
});
