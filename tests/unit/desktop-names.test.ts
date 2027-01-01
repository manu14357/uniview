import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { endingAt, freeName, NO_RULE, problemOfName, renameBy, type RenameRule } from '../../desktop/src/state/names';

describe('what a file can be called', () => {
  it.each(['a.stp', '.gitignore', 'Gärten 2 (neu).pdf', 'console.log', 'com10', 'nul-ring.stp', 'x'.repeat(255)])('takes %s', (name) => expect(problemOfName(name, ['b.stp'])).toBe(''));
  it.each([
    ['', /Type/],
    ['   ', /Type/],
    ['a/b', /cannot have/],
    ['a\\b', /cannot have/],
    ['what?', /cannot have/],
    ['a\tb', /cannot have/],
    ['..', /end with a dot/],
    ['a.', /end with a dot/],
    ['a ', /end with a dot/],
    ['NUL', /“NUL” for itself/],
    ['con.stp', /“con” for itself/],
    ['LPT1.tar.gz', /“LPT1” for itself/],
    ['x'.repeat(256), /too long/],
    ['B.STP', /already here/],
    ['GA\u0308RTEN', /already here/],
  ])('says what is wrong with “%s”', (name, words) => expect(problemOfName(name, ['b.stp', 'gärten'])).toMatch(words));
  it('lets a file keep its name, or change only its large letters', () => {
    expect(problemOfName('b.stp', ['b.stp'], 'b.stp')).toBe('');
    expect(problemOfName('B.stp', ['b.stp'], 'b.stp')).toBe('');
    expect(problemOfName('a.stp', ['a.stp', 'b.stp'], 'b.stp')).toMatch(/already here/);
  });
});

describe('the ending of a name', () => {
  it.each([
    ['a.stp', '.stp'],
    ['a.b.STEP', '.STEP'],
    ['bolt.prt.3', '.prt.3'],
    ['BOLT.ASM.12', '.ASM.12'],
    ['a.tar.gz', '.tar.gz'],
    ['.gitignore', ''],
    ['.config.json', '.json'],
    ['Makefile', ''],
    ['1. Draft', ''],
    ['a.', ''],
  ])('of %s is “%s”', (name, ending) => expect(name.slice(endingAt(name))).toBe(ending));
  it('is none for a folder', () => expect(endingAt('v1.2', true)).toBe(4));
});

describe('a name that is free', () => {
  it.each([
    ['a.stp', [], 'a.stp'],
    ['a.stp', ['A.STP'], 'a (2).stp'],
    ['a.stp', ['a.stp', 'a (2).stp'], 'a (3).stp'],
    ['a (2).stp', ['a (2).stp'], 'a (3).stp'],
    ['Report (2026).pdf', ['Report (2026).pdf'], 'Report (2026) (2).pdf'],
    ['bolt.prt.3', ['bolt.prt.3'], 'bolt (2).prt.3'],
    ['.gitignore', ['.gitignore'], '.gitignore (2)'],
  ])('for %s beside %j is %s', (name, taken, free) => expect(freeName(name, taken)).toBe(free));
  it('has the number at the end for a folder', () => expect(freeName('v1.2', ['v1.2'], true)).toBe('v1.2 (2)'));
});

describe('renaming many files', () => {
  const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `C:\\work\\${name}`, isFolder: false, size: 1, modified: new Date(2026, 0, 2, 12).getTime(), ...more });
  const named = (rule: Partial<RenameRule>, ...names: string[]) => renameBy(names.map((name) => entry(name)), { ...NO_RULE, ...rule });

  it('changes nothing without a rule', () => expect(named({}, 'a.stp', '.gitignore')).toEqual(['a.stp', '.gitignore']));
  it('finds and replaces all there is, but not in the ending', () => {
    expect(named({ find: 'ST', replace: 'x' }, 'st-Stand.stp')).toEqual(['x-xand.stp']);
    expect(named({ find: 'ST', replace: 'x', isCaseSensitive: true }, 'st-STand.stp')).toEqual(['st-xand.stp']);
    expect(named({ find: '.step', replace: '.stp', alsoEnding: true }, 'a.step')).toEqual(['a.stp']);
  });
  it('takes signs as they are, unless they are a pattern', () => {
    expect(named({ find: 'a.b(1)', replace: '$1$&' }, 'a.b(1).stp', 'axb(1).stp')).toEqual(['$1$&.stp', 'axb(1).stp']);
    expect(named({ find: '(\\d+)-(\\w+)', replace: '$2_$1', isPattern: true }, '12-bolt.stp')).toEqual(['bolt_12.stp']);
  });
  it('leaves all names alone while a pattern is no good', () => {
    expect(named({ find: '(', isPattern: true, pattern: '{number}', letters: 'upper' }, 'a.stp', 'b.stp')).toEqual(['a.stp', 'b.stp']);
  });
  it('counts', () => {
    expect(named({ pattern: 'Part {number}', start: 8, step: 2, digits: 3 }, 'a.stp', 'b.ipt', 'bolt.prt.3')).toEqual(['Part 008.stp', 'Part 010.ipt', 'Part 012.prt.3']);
  });
  it('puts pieces together', () => {
    expect(named({ pattern: '{date} {name}' }, 'a.stp')).toEqual(['2026-01-02 a.stp']);
    expect(named({ pattern: '{NAME}_{ext}.{ext}' }, 'a.stp', 'Makefile')).toEqual(['a_stp.stp', 'Makefile_']);
    expect(named({ pattern: '{what}' }, 'a.stp')).toEqual(['{what}.stp']);
    expect(named({ find: 'old', replace: 'new', pattern: '{name}-{number}' }, 'old.stp')).toEqual(['new-01.stp']);
  });
  it('changes letters, in the ending only when that is wanted', () => {
    expect(named({ letters: 'upper' }, 'a.stp')).toEqual(['A.stp']);
    expect(named({ letters: 'upper', pattern: '{name}.{ext}' }, 'a.stp')).toEqual(['A.stp']);
    expect(named({ letters: 'lower', alsoEnding: true }, 'A.STP')).toEqual(['a.stp']);
    expect(named({ letters: 'words' }, "BRACKET left-hand 10mm o'neill.stp")).toEqual(["Bracket Left-Hand 10mm O'neill.stp"]);
  });
  it('takes the dots of a folder as part of its name', () => {
    expect(renameBy([entry('v1.2', { isFolder: true })], { ...NO_RULE, pattern: '{name}-{number}' })).toEqual(['v1.2-01']);
  });
});
