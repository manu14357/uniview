import { describe, expect, it } from 'vitest';
import { choicesOf, findChoices, usedNext } from '../../desktop/src/around/finding';
import { compareFiles, progressOf, shareOf, spokenOf, titleOf } from '../../desktop/src/around/jobWords';
import { folderEntry, isOnNetwork, nameOf, roomOf } from '../../desktop/src/around/places';
import { steady } from '../../desktop/src/around/Menu';
import { planRenaming, problemOfPattern } from '../../desktop/src/around/renaming';
import { scoreOf } from '../../desktop/src/around/score';
import type { Entry } from '../../desktop/src/entry';
import { NO_RULE } from '../../desktop/src/state/names';
import type { Action, Drive, Job } from '../../desktop/src/types';

const action = (id: string, label: string, more: Partial<Action> = {}): Action => ({ id, label, run: () => undefined, ...more });

describe('finding by a few letters', () => {
  const best = (words: string, labels: string[]) => labels.map((label) => ({ label, found: scoreOf(words, label) })).filter(({ found }) => found).sort((a, b) => b.found!.score - a.found!.score)[0]?.label;
  it('takes letters in their order', () => {
    expect(scoreOf('cpa', 'Copy path')?.at).toEqual([0, 5, 6]);
    expect(scoreOf('xyz', 'Copy path')).toBeNull();
    expect(scoreOf('ypc', 'Copy path')).toBeNull();
    expect(scoreOf('', 'Copy path')).toEqual({ score: 0, at: [] });
  });
  it('likes the starts of words and letters side by side', () => {
    expect(best('nt', ['Count', 'New tab'])).toBe('New tab');
    expect(best('copy', ['Close other tabs, papers, yes', 'Copy'])).toBe('Copy');
    expect(best('sort', ['Show others right', 'Sort by'])).toBe('Sort by');
  });
  it('lays submenus out flat, and has places too', () => {
    const choices = choicesOf([action('sort', 'Sort by', { more: [action('sort-name', 'Name')] }), action('paste', 'Paste', { isOff: true })], [{ name: 'Parts', path: 'C:\\Parts' }]);
    expect(choices.map(({ id, label }) => [id, label])).toEqual([
      ['sort-name', 'Sort by › Name'],
      ['paste', 'Paste'],
      ['place:C:\\Parts', 'Parts'],
    ]);
    // What cannot be done now comes last.
    expect(findChoices(choices, 'pa', []).hits.map(({ choice }) => choice.label)).toEqual(['Parts', 'Paste']);
    const { hits, recent } = findChoices(choices, '', ['paste', 'gone']);
    expect([hits.map(({ choice }) => choice.id), recent]).toEqual([['paste', 'sort-name', 'place:C:\\Parts'], 1]);
  });
  it('keeps the last eight', () => {
    const used = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];
    expect(usedNext(used, 'c')).toEqual(['c', 'a', 'b', 'd', 'e', 'f', 'g', 'h']);
    expect(usedNext(used, 'i')).toEqual(['i', 'a', 'b', 'c', 'd', 'e', 'f', 'g']);
  });
});

it('goes to a path that is typed', () => {
  const first = (words: string) => findChoices([], words, []).hits[0]?.choice.path;
  expect(first('c:\\Work\\Parts')).toBe('c:\\Work\\Parts');
  expect(first(' "\\\\server\\work" ')).toBe('\\\\server\\work');
  expect(first('/Users/ada')).toBe('/Users/ada');
  expect(first('D:')).toBe('D:');
  expect(first('copy')).toBeUndefined();
});

describe('a menu that is open', () => {
  const first = [action('open', 'Open'), action('unpack', 'Unpack'), action('trash', 'Move to the Recycle Bin')];
  it('keeps every row in its place', () => {
    const now = steady(first, [action('measure', 'Measure'), action('trash', 'Move to the Recycle Bin', { isOff: true }), action('open', 'Open all')]);
    expect(now.map(({ id, label, isOff }) => [id, label, isOff ?? false])).toEqual([
      ['open', 'Open all', false],
      ['unpack', 'Unpack', true],
      ['trash', 'Move to the Recycle Bin', true],
    ]);
  });
});

describe('what work on files says', () => {
  const job = (more: Partial<Job> = {}): Job => ({ id: 1, kind: 'copy', state: 'running', place: 'C:\\Parts', current: '', files: 0, allFiles: 1204, bytes: 0, allBytes: 8e9, speed: 0, ms: 0, question: null, problems: [], made: [], skipped: 0, ...more });
  it('in words', () => {
    expect(titleOf(job(), false)).toBe('Copying 1,204 files to Parts');
    expect(titleOf(job({ state: 'done', files: 1204, ms: 842 }), false)).toBe('Copied 1,204 files in 842 ms');
    expect(titleOf(job({ kind: 'trash', allFiles: 1 }), false)).toBe('Moving 1 file to the Recycle Bin');
    expect(titleOf(job({ kind: 'trash', allFiles: 1 }), true)).toBe('Moving 1 file to the Trash');
    expect(titleOf(job({ state: 'cancelled' }), false)).toBe('Cancelled, nothing was changed');
  });
  it('in numbers', () => {
    expect(progressOf(job({ bytes: 3.2e9, speed: 410e6 }))).toMatch(/^3\.2 GB of 8\.0 GB · 410 MB\/s · \d+ s left$/);
    expect(progressOf(job({ allBytes: 0, files: 3, allFiles: 9 }))).toBe('3 of 9 files');
    expect(shareOf(job({ state: 'counting' }))).toBeNull();
    expect(shareOf(job({ bytes: 2e9 }))).toBe(0.25);
  });
  it('aloud when it asks or ends', () => {
    const file = { path: 'C:\\Parts\\a.stp', size: 5, modified: 10_000 };
    const question = { from: { ...file, path: 'D:\\a.stp', modified: 20_000 }, to: { ...file, size: 6 } };
    expect(spokenOf(job({ state: 'asking', question }), false)).toContain('“a.stp”');
    expect(compareFiles(question)).toEqual({ newer: 'from', larger: 'to' });
    expect(compareFiles({ from: file, to: { ...file, modified: 11_500 } })).toEqual({ newer: null, larger: null });
  });
});

describe('renaming many files', () => {
  const entry = (name: string): Entry => ({ name, path: `C:\\work\\${name}`, isFolder: false, size: 1, modified: 1 });
  const files = ['a.stp', 'b.stp', 'c.stp'].map(entry);
  const plan = (rule: Partial<typeof NO_RULE>, others: string[] = []) => planRenaming(files, [...files.map(({ name }) => name), ...others], { ...NO_RULE, ...rule });
  it('counts those that change', () => {
    expect(plan({})).toEqual({ names: ['a.stp', 'b.stp', 'c.stp'], problems: new Map(), changed: 0 });
    expect(plan({ find: 'a', replace: 'x' })).toEqual({ names: ['x.stp', 'b.stp', 'c.stp'], problems: new Map(), changed: 1 });
  });
  it('finds names that are taken, that are there twice and that cannot be', () => {
    expect([...plan({ find: 'a', replace: 'x' }, ['X.stp']).problems]).toEqual([[0, 'This name is taken.']]);
    expect([...plan({ find: 'a', replace: 'b' }).problems.keys()]).toEqual([0, 1]);
    expect([...plan({ find: 'a', replace: 'a?' }).problems.keys()]).toEqual([0]);
  });
  it('lets names move on to those that become free', () => {
    const numbered = ['1.stp', '2.stp'].map(entry);
    const { names, problems } = planRenaming(numbered, ['1.stp', '2.stp'], { ...NO_RULE, pattern: '{number}', start: 2, digits: 1 });
    expect([names, problems.size]).toEqual([['2.stp', '3.stp'], 0]);
  });
  it('waits for an expression that is still typed', () => {
    expect(problemOfPattern({ isPattern: true, find: '(' })).not.toBe('');
    expect(problemOfPattern({ isPattern: false, find: '(' })).toBe('');
    expect(plan({ isPattern: true, find: '(' }).changed).toBe(0);
  });
});

describe('places', () => {
  const drive = (more: Partial<Drive>): Drive => ({ name: 'Data', path: 'D:\\', kind: 'disk', total: 100, free: 50, hasBin: true, ...more });
  it('have a name', () => {
    expect(['C:\\work\\Parts', 'C:\\', '/', '/Users/me/', '\\\\server\\share'].map(nameOf)).toEqual(['Parts', 'C:', '/', 'me', 'share']);
    expect(folderEntry('C:\\work')).toMatchObject({ name: 'work', isFolder: true });
  });
  it('say how much room there is', () => {
    expect([50, 9, 4].map((free) => roomOf(drive({ free })))).toEqual(['enough', 'little', 'none']);
    expect(roomOf(drive({ total: 0, free: 0 }))).toBe('enough');
  });
  it('can be on a network', () => {
    const drives = [drive({}), drive({ path: 'N:\\', kind: 'network' })];
    expect(['D:\\a', 'n:\\a', '\\\\server\\share\\a'].map((path) => isOnNetwork(path, drives))).toEqual([false, true, true]);
  });
});
