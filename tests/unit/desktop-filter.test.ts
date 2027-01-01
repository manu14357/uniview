import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { matcher, parseSearch } from '../../desktop/src/state/filter';

describe('words in a name', () => {
  it.each([
    ['', 'a.stp', true],
    ['bolt m8', 'M8 Bolt.stp', true],
    ['bolt m8', 'Bolt M6.stp', false],
    ['gärten', 'GA\u0308RTEN.pdf', true],
    ['a.b', 'axb', false],
    ['(1)', 'copy (1).stp', true],
    ['*.stp', 'a.STP', true],
    ['*.stp', 'a.stp.txt', false],
    ['part-??.*', 'part-07.ipt', true],
    ['part-??.*', 'part-7.ipt', false],
    ['bolt*m8 steel', 'bolt steel m8', true],
    ['*[1]*', 'a [1].stp', true],
  ])('%s in %s: %s', (words, name, isIn) => expect(matcher(words)(name)).toBe(isIn));
});

describe('what is typed into the search', () => {
  const nothing = { words: '', extensions: [] };
  it('is words, mostly', () => {
    expect(parseSearch('  Bolt   m8 ')).toEqual({ words: 'Bolt m8', extensions: [] });
    expect(parseSearch('a:b bolt*')).toEqual({ words: 'a:b bolt*', extensions: [] });
    expect(parseSearch('')).toEqual(nothing);
  });
  it('can have endings', () => {
    expect(parseSearch('*.STP bolt')).toEqual({ words: 'bolt', extensions: ['stp'] });
    expect(parseSearch('ext:stp,.Step,stp')).toEqual({ words: '', extensions: ['stp', 'step'] });
    expect(parseSearch('*.*').words).toBe('*.*');
  });
  it('can have sizes, counted as they are shown', () => {
    expect(parseSearch('size:>10mb')).toEqual({ ...nothing, minSize: 10e6 });
    expect(parseSearch('SIZE:<1GB')).toEqual({ ...nothing, maxSize: 1e9 });
    expect(parseSearch('size:>=1.5k size:<2m')).toEqual({ ...nothing, minSize: 1500, maxSize: 2e6 });
    expect(parseSearch('size:5mb..10mb')).toEqual({ ...nothing, minSize: 5e6, maxSize: 10e6 });
    expect(parseSearch('size:0')).toEqual({ ...nothing, maxSize: 0 });
  });
  it('can have a kind', () => {
    expect(parseSearch('kind:folder old')).toEqual({ words: 'old', extensions: [], isFoldersOnly: true });
    expect(parseSearch('kind:drawing').extensions).toEqual(expect.arrayContaining(['dwg', 'dxf']));
    expect(parseSearch('kind:drawing').extensions).not.toContain('stp');
  });
  it('has no condition while it is still typed, and no word that is not known', () => {
    for (const text of ['ext:', 'size:', 'size:>', 'size:<=', 'date:', 'kind:']) expect([text, parseSearch(text)]).toEqual([text, nothing]);
    expect(parseSearch('size:big').words).toBe('size:big');
  });

  describe('with a date', () => {
    beforeEach(() => vi.useFakeTimers({ now: new Date(2026, 4, 21, 15), toFake: ['Date'] })); // a Thursday
    afterEach(() => vi.useRealTimers());
    const at = (...when: [number, number, number]) => new Date(...when).getTime();
    it.each([
      ['today', { since: at(2026, 4, 21) }],
      ['yesterday', { since: at(2026, 4, 20), until: at(2026, 4, 21) - 1 }],
      ['week', { since: at(2026, 4, 18) }],
      ['month', { since: at(2026, 4, 1) }],
      ['year', { since: at(2026, 0, 1) }],
      ['2025', { since: at(2025, 0, 1), until: at(2026, 0, 1) - 1 }],
      ['2025-12', { since: at(2025, 11, 1), until: at(2026, 0, 1) - 1 }],
      ['2025-02-28', { since: at(2025, 1, 28), until: at(2025, 2, 1) - 1 }],
    ])('%s', (text, range) => expect(parseSearch(`date:${text}`)).toEqual({ ...nothing, ...range }));
  });
});
