import { describe, expect, it } from 'vitest';
import { compareFolders } from '../../desktop/src/around/comparing';
import type { Entry } from '../../desktop/src/entry';

const entry = (side: string, name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\${side}\\${name}`, isFolder: false, size: 10, modified: 1_000_000, ...more });
const left = (name: string, more?: Partial<Entry>) => entry('left', name, more);
const right = (name: string, more?: Partial<Entry>) => entry('right', name, more);
const states = (a: Entry[], b: Entry[]) => compareFolders(a, b).map(({ name, difference }) => [name, difference]);

describe('comparing two folders', () => {
  it('tells what is only on one side', () => {
    expect(states([left('a.stp'), left('b.stp')], [right('b.stp'), right('c.stp')])).toEqual([
      ['a.stp', 'only-left'],
      ['b.stp', 'same'],
      ['c.stp', 'only-right'],
    ]);
    expect(compareFolders([], [])).toEqual([]);
  });

  it('tells which one is newer, and lets two seconds pass', () => {
    const later = (ms: number) => ({ modified: 1_000_000 + ms });
    expect(states([left('a.stp', later(2001))], [right('a.stp')])).toEqual([['a.stp', 'newer-left']]);
    expect(states([left('a.stp')], [right('a.stp', later(2001))])).toEqual([['a.stp', 'newer-right']]);
    expect(states([left('a.stp', later(2000))], [right('a.stp')])).toEqual([['a.stp', 'same']]);
    expect(states([left('a.stp', { size: 11 })], [right('a.stp')])).toEqual([['a.stp', 'other']]);
  });

  it('finds the same name in other letters, but first the very same one', () => {
    const [pair] = compareFolders([left('Part.STP')], [right('part.stp')]);
    expect([pair.left?.name, pair.right?.name, pair.difference]).toEqual(['Part.STP', 'part.stp', 'same']);
    const both = compareFolders([left('A.stp'), left('a.stp')], [right('a.stp')]);
    expect(both.filter((one) => one.right).map((one) => one.left?.name)).toEqual(['a.stp']);
  });

  it('has folders first, and numbers by their value', () => {
    const all = compareFolders([left('part 10.stp'), left('Zoo', { isFolder: true })], [right('part 9.stp'), right('Zoo', { isFolder: true, modified: 5 })]);
    expect(all.map(({ name }) => name)).toEqual(['Zoo', 'part 9.stp', 'part 10.stp']);
    expect(all[0].difference).toBe('same');
    expect(states([left('a', { isFolder: true })], [right('a')])).toEqual([['a', 'other']]);
  });
});
