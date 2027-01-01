import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { NOTHING, select, selectAll, selectBox, selectOthers, selectSameKind, stillThere, type Selection } from '../../desktop/src/state/selection';

const entry = (name: string, isFolder = false): Entry => ({ name, path: name, isFolder, size: 1, modified: 1 });
const order = [entry('Sub', true), entry('a.stp'), entry('b.pdf'), entry('c.step'), entry('d.pdf')];
const paths = (selection: Selection) => [...selection.paths];

describe('the selection', () => {
  it('is one file after a click', () => {
    expect(select(selectAll(order), 'b.pdf', 'only', order)).toEqual({ paths: new Set(['b.pdf']), anchor: 'b.pdf', at: 'b.pdf' });
  });
  it('gets one more, or loses it, with Ctrl', () => {
    const two = select(select(NOTHING, 'a.stp', 'only', order), 'c.step', 'toggle', order);
    expect(paths(two)).toEqual(['a.stp', 'c.step']);
    const one = select(two, 'a.stp', 'toggle', order);
    expect(one).toEqual({ paths: new Set(['c.step']), anchor: 'a.stp', at: 'a.stp' });
    expect(NOTHING.paths.size).toBe(0);
  });
  it('is a range with Shift, always from the same file on', () => {
    const from = select(NOTHING, 'b.pdf', 'only', order);
    const down = select(from, 'd.pdf', 'range', order);
    expect(down).toEqual({ paths: new Set(['b.pdf', 'c.step', 'd.pdf']), anchor: 'b.pdf', at: 'd.pdf' });
    expect(paths(select(down, 'Sub', 'range', order))).toEqual(['Sub', 'a.stp', 'b.pdf']);
  });
  it('is one file when there is nothing to begin a range at', () => {
    expect(paths(select(NOTHING, 'c.step', 'range', order))).toEqual(['c.step']);
    expect(paths(select({ paths: new Set(['gone']), anchor: 'gone', at: 'gone' }, 'c.step', 'range', order))).toEqual(['c.step']);
  });
  it('can be all, the others, or those of the same kind', () => {
    expect(paths(selectAll(order))).toHaveLength(5);
    expect(selectAll([])).toEqual(NOTHING);
    const one = select(NOTHING, 'a.stp', 'only', order);
    expect(paths(selectOthers(one, order))).toEqual(['Sub', 'b.pdf', 'c.step', 'd.pdf']);
    expect(paths(selectSameKind(one, order))).toEqual(['a.stp', 'c.step']);
    expect(paths(selectSameKind(select(NOTHING, 'Sub', 'only', order), order))).toEqual(['Sub']);
  });
  it('is what a box touches, with what was there when Ctrl is held', () => {
    const before = select(NOTHING, 'a.stp', 'only', order);
    expect(paths(selectBox(before, ['b.pdf', 'c.step'], false))).toEqual(['b.pdf', 'c.step']);
    expect(paths(selectBox(before, ['b.pdf', 'c.step'], true))).toEqual(['a.stp', 'b.pdf', 'c.step']);
    expect(selectBox(before, [], false)).toEqual(NOTHING);
    expect(selectBox(before, [], true)).toEqual(before);
  });
  it('loses what is gone, and is the same object otherwise', () => {
    const some = select(select(NOTHING, 'a.stp', 'only', order), 'c.step', 'toggle', order);
    expect(stillThere(some, order)).toBe(some);
    expect(stillThere(NOTHING, [])).toBe(NOTHING);
    expect(stillThere(some, order.slice(0, 3))).toEqual({ paths: new Set(['a.stp']), anchor: null, at: null });
  });
});
