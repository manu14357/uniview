import { describe, expect, it } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { readSettings, settingsFile } from '../../desktop/src/settings/list';
import { NO_RULE } from '../../desktop/src/state/names';
import { DEFAULTS } from '../../desktop/src/state/settings';
import { asked, folderKey, planTidy, targetsOf, type TidyInput, type TidyStep } from '../../desktop/src/tidy/plan';
import { canTidy, copiesOf, coveredBy, fillTemplate, fitter, goodStore, isGood, isMadeBy, newRule, packedStore, problemOfTemplate, problemsOf, PROPOSALS, setOf, tidyKindOf, withRules, withSet, wordsOf, type Deed, type Rule, type Test } from '../../desktop/src/tidy/rules';

const NOW = new Date(2026, 4, 20, 12).getTime();
const DAY = 86_400_000;
const FOLDER = 'C:\\Downloads';
const entry = (path: string, more: Partial<Entry> = {}): Entry => ({ path: `${FOLDER}\\${path}`, name: path.split('\\').pop()!, isFolder: false, size: 1000, modified: NOW, created: NOW, ...more });
const rule = (tests: Test[], deed: Deed = { does: 'trash' }, more: Partial<Rule> = {}): Rule => ({ ...newRule(), tests, deed, ...more });
const fits = (test: Test | Test[], one: Entry, match: Rule['match'] = 'all') => fitter({ tests: Array.isArray(test) ? test : [test], match }, NOW)(one);
const plan = (entries: Entry[], rules: Rule[], more: Partial<TidyInput> = {}) => planTidy({ folder: FOLDER, entries, rules, now: NOW, hasBin: true, bin: 'Recycle Bin', tags: [{ id: 'red', name: 'Urgent' }], tagsOf: () => [], ...more });
/** `name > what` of each step, paths from the folder on. */
const short = (steps: TidyStep[]) => steps.map(({ entry: { path }, deed, problem }) => `${path.slice(FOLDER.length + 1)} > ${problem ? '!' : ''}${deed.does === 'move' ? deed.to.replace(`${FOLDER}\\`, '') : deed.does === 'tag' ? `#${deed.tag}` : 'bin'}`);

describe('conditions of a rule', () => {
  it('look at the name', () => {
    const name = (how: 'contains' | 'begins' | 'ends' | 'pattern', text: string, of: string) => fits({ about: 'name', how, text }, entry(of));
    expect(name('contains', 'VOICE', 'Invoice 1.pdf')).toBe(true);
    expect(name('begins', 'inv', 'Invoice 1.pdf')).toBe(true);
    expect(name('begins', 'voice', 'Invoice 1.pdf')).toBe(false);
    expect(name('ends', ' 1', 'Invoice 1.pdf')).toBe(true);
    expect(name('ends', '1.pdf', 'Invoice 1.pdf')).toBe(true);
    expect(name('ends', 'voice', 'Invoice 1.pdf')).toBe(false);
    expect(name('pattern', 'inv* ?.pdf', 'Invoice 1.pdf')).toBe(true);
    expect(name('pattern', 'inv* ?.pdf', 'Invoice 12.pdf')).toBe(false);
    expect(name('pattern', '*.pdf', 'a.pdf.txt')).toBe(false);
    expect(name('pattern', 'a(1).txt', 'a(1).txt')).toBe(true);
    expect(name('pattern', 'a', 'abc')).toBe(false);
    // macOS gives an accent apart from its letter.
    expect(name('contains', 'gärt', 'Ga\u0308rten.txt')).toBe(true);
    expect(name('contains', ' ', 'a b')).toBe(false);
  });
  it('look at the ending and the kind', () => {
    const ending = (text: string, of: string) => fits({ about: 'ending', text }, entry(of));
    expect(ending('pdf, .DOCX *.stp', 'a.docx')).toBe(true);
    expect(ending('pdf', 'pdf')).toBe(false);
    expect(ending('gz', 'a.tar.gz') && ending('tar.gz', 'a.tar.gz')).toBe(true);
    expect(ending('tar.gz', 'a.gz')).toBe(false);
    expect(ending('prt', 'bolt.prt.3')).toBe(true);
    expect([tidyKindOf('a.step'), tidyKindOf('a.dwg'), tidyKindOf('a.zip'), tidyKindOf('a.rar'), tidyKindOf('setup.EXE'), tidyKindOf('a.qqq')]).toEqual(['model', 'drawing', 'archive', 'archive', 'program', 'other']);
    expect(fits({ about: 'kind', kinds: ['image', 'model'] }, entry('a.jpg'))).toBe(true);
    expect(fits({ about: 'kind', kinds: ['image'] }, entry('a.pdf'))).toBe(false);
  });
  it('look at the size and the dates', () => {
    expect(fits({ about: 'size', how: 'larger', amount: 1, unit: 'MB' }, entry('a', { size: 1_000_001 }))).toBe(true);
    expect(fits({ about: 'size', how: 'larger', amount: 1, unit: 'MB' }, entry('a', { size: 1_000_000 }))).toBe(false);
    expect(fits({ about: 'size', how: 'smaller', amount: 1, unit: 'KB' }, entry('a', { size: 999 }))).toBe(true);
    const old = entry('a', { modified: NOW - 61 * DAY, created: NOW - 10 * DAY });
    expect(fits({ about: 'changed', how: 'before', days: 60 }, old)).toBe(true);
    expect(fits({ about: 'changed', how: 'within', days: 60 }, old)).toBe(false);
    expect(fits({ about: 'created', how: 'before', days: 60 }, old)).toBe(false);
    expect(fits({ about: 'created', how: 'within', days: 11 }, old)).toBe(true);
    // Without a date nothing is guessed.
    for (const how of ['before', 'within'] as const) expect(fits({ about: 'created', how, days: 1 }, entry('a', { created: undefined }))).toBe(false);
  });
  it('are all needed, or any of them', () => {
    const tests: Test[] = [{ about: 'ending', text: 'pdf' }, { about: 'name', how: 'contains', text: 'bill' }];
    expect([fits(tests, entry('bill.pdf')), fits(tests, entry('a.pdf')), fits(tests, entry('a.pdf'), 'any'), fits(tests, entry('a.txt'), 'any')]).toEqual([true, false, true, false]);
  });
  it('leave folders alone unless they are asked for, and what is still loaded', () => {
    const folder = entry('bills', { isFolder: true });
    expect(fits([], entry('a.txt'))).toBe(true);
    expect(fits([], folder)).toBe(false);
    expect(fits({ about: 'name', how: 'contains', text: 'bill' }, folder)).toBe(false);
    expect(fits([{ about: 'folder' }, { about: 'name', how: 'contains', text: 'bill' }], folder)).toBe(true);
    expect(fits({ about: 'folder' }, entry('a.txt'))).toBe(false);
    expect(fits([], entry('film.mp4.crdownload'))).toBe(false);
    expect(fits([], entry('film.mp4.crdownload', { modified: NOW - 2 * DAY }))).toBe(true);
  });
});

describe('folders from a template', () => {
  it('have the values of the file', () => {
    const photo = entry('ähre.JPG', { modified: new Date(2026, 0, 5).getTime() });
    expect(fillTemplate('Pictures/{year}-{month}/{day}', photo)).toEqual(['Pictures', '2026-01', '05']);
    expect(fillTemplate('{kind}\\{EXT}/{first  letter}', photo)).toEqual(['Images', 'jpg', 'Ä']);
    expect(fillTemplate('{first letter}', entry('7 days.txt'))).toEqual(['0-9']);
    expect(fillTemplate('{first letter}', entry('_(x).txt'))).toEqual(['#']);
    expect(fillTemplate('{ext}', entry('README'))).toEqual(['No ending']);
    expect(fillTemplate('{year}', entry('a', { modified: 0, created: 0 }))).toEqual(['No date']);
  });
  it('have good names whatever the file is called', () => {
    for (const name of ['a.con', 'a.NUL', 'a.co:m', 'a.b?c', 'a.x ', 'a.\u0001']) {
      const [folder] = fillTemplate('{ext}', entry(name));
      expect(folder).toMatch(/^[^<>:"/\\|?*]+$/);
      expect(problemOfTemplate(folder)).toBe('');
    }
    expect(fillTemplate('{ext}', entry('a.con'))).toEqual(['con_']);
  });
  it('are told when they are no good', () => {
    for (const good of ['{kind}', 'Documents/{year}', 'a\\b\\', '{Year} {month}', 'Old files']) expect(problemOfTemplate(good)).toBe('');
    for (const bad of ['', '  ', 'C:\\x', '\\x', '/x', '\\\\server\\x', 'a//b', '{size}', '{year', 'year}', 'a?', 'con', 'a/LPT1/b', '..', 'a/../b', 'a.']) expect(problemOfTemplate(bad), bad).not.toBe('');
  });
  it('are known again', () => {
    expect(isMadeBy('{kind}/{year}', ['Documents'])).toBe(true);
    expect(isMadeBy('{kind}/{year}', ['Documents', '2019'])).toBe(true);
    expect(isMadeBy('{kind}/{year}', ['Projects'])).toBe(false);
    const report = entry('Documents\\2019\\report.pdf');
    expect(isMadeBy('{kind}/{year}', ['Documents', '2019'], report)).toBe(true);
    expect(isMadeBy('{kind}/{year}', ['Images', '2019'], report)).toBe(false);
    expect(isMadeBy('{ext}', ['project'], report)).toBe(false);
  });
});

describe('a plan', () => {
  const kinds = () => rule([], { does: 'sort', template: '{kind}' }, { name: 'By kind' });

  it('takes the first rule that fits', () => {
    const rules = [rule([{ about: 'ending', text: 'pdf' }], { does: 'sort', template: 'Paper' }, { isOn: false }), rule([{ about: 'ending', text: 'pdf' }], { does: 'tag', tag: 'red' }), kinds()];
    const steps = plan([entry('a.pdf'), entry('b.jpg')], rules);
    expect(short(steps)).toEqual(['a.pdf > #red', 'b.jpg > Images\\b.jpg']);
    expect(steps.map(({ rule: name, shown }) => [name, shown])).toEqual([
      ['Rule 2', 'Urgent'],
      ['By kind', 'Images'],
    ]);
    // Also when it has nothing to do any more.
    expect(short(plan([entry('a.pdf')], rules, { tagsOf: () => ['red'] }))).toEqual([]);
  });
  it('leaves out rules that are not complete', () => {
    expect(plan([entry('a.pdf')], [newRule(), rule([{ about: 'kind', kinds: [] }])])).toEqual([]);
  });
  it('gives two files of one name two names', () => {
    const files = [entry('a.txt'), entry('sub\\a.txt'), entry('sub\\x\\A.txt')];
    const rules = [rule([], { does: 'sort', template: 'Text' })];
    const steps = plan(files, rules, { names: new Map([[folderKey(`${FOLDER}\\Text`), ['a (2).TXT']]]) });
    expect(short(steps)).toEqual(['a.txt > Text\\a.txt', 'sub\\a.txt > Text\\a (3).txt', 'sub\\x\\A.txt > Text\\A (4).txt']);
    expect(steps.map(({ newName }) => newName)).toEqual([undefined, 'a (3).txt', 'A (4).txt']);
    expect(targetsOf(steps)).toEqual([`${FOLDER}\\Text`]);
  });
  it('leaves alone what the rules made, and only looks into other folders', () => {
    const files = [entry('Documents', { isFolder: true }), entry('work', { isFolder: true }), entry('Documents\\2019\\a.pdf'), entry('work\\b.pdf'), entry('Documents\\c.jpg')];
    const rules = [rule([{ about: 'folder' }], { does: 'sort', template: 'Folders' }, { isOn: false }), rule([], { does: 'sort', template: '{kind}/{year}' })];
    expect(short(plan(files, rules))).toEqual(['work\\b.pdf > Documents\\2026\\b.pdf', 'Documents\\c.jpg > Images\\2026\\c.jpg']);
  });
  it('moves a folder as a whole', () => {
    const files = [entry('old', { isFolder: true }), entry('old\\a.pdf'), entry('old\\sub', { isFolder: true }), entry('Folders', { isFolder: true }), entry('Folders\\x.pdf')];
    const rules = [rule([{ about: 'folder' }], { does: 'sort', template: 'Folders' }), kinds()];
    expect(short(plan(files, rules))).toEqual(['old > Folders\\old']);
    // A folder that files go to is left alone.
    expect(short(plan([entry('old', { isFolder: true }), entry('a.pdf')], [rule([{ about: 'folder' }], { does: 'trash' }), rule([], { does: 'sort', template: 'old' })]))).toEqual(['a.pdf > old\\a.pdf']);
  });
  it('knows a folder elsewhere, and one that is not there', () => {
    const rules = [rule([], { does: 'move', path: 'D:\\Archive' })];
    expect(short(plan([entry('a.txt')], rules))).toEqual(['a.txt > D:\\Archive\\a.txt']);
    const [away] = plan([entry('a.txt')], rules, { names: new Map([[folderKey('D:\\Archive'), null]]) });
    expect(away.problem).toContain('not there');
    expect(asked([away])).toEqual([]);
    // The folder above is no place that the rules made, and the folder itself has nothing to do.
    expect(short(plan([entry('a.txt')], [rule([], { does: 'move', path: 'C:\\' })]))).toEqual(['a.txt > C:\\a.txt']);
    expect(plan([entry('a.txt')], [rule([], { does: 'move', path: 'c:\\downloads\\' })])).toEqual([]);
    expect(short(plan([entry('Keep', { isFolder: true }), entry('Keep\\x\\b.txt'), entry('a.txt')], [rule([{ about: 'folder' }]), rule([], { does: 'move', path: `${FOLDER}\\Keep` })]))).toEqual(['a.txt > Keep\\a.txt']);
  });
  it('renames, with numbers for the files of the rule only', () => {
    const rules = [rule([{ about: 'kind', kinds: ['image'] }], { does: 'rename', rule: { ...NO_RULE, pattern: 'Trip {number}' } })];
    expect(short(plan([entry('b.jpg'), entry('x.txt'), entry('a.JPG'), entry('trip 02.jpg')], rules))).toEqual(['b.jpg > Trip 01.jpg', 'a.JPG > Trip 02 (2).JPG', 'trip 02.jpg > Trip 03.jpg']);
    const lower = [rule([], { does: 'rename', rule: { ...NO_RULE, letters: 'lower' } })];
    expect(short(plan([entry('ABC.txt'), entry('abd.txt')], lower))).toEqual(['ABC.txt > abc.txt']);
    const bad = [rule([], { does: 'rename', rule: { ...NO_RULE, find: 'a', replace: '?' } })];
    expect(plan([entry('a.txt')], bad)[0].problem).toContain('cannot have');
    // A name that is there is never used again, and neither is one that another file leaves.
    const swap = [rule([{ about: 'name', how: 'begins', text: 'a' }], { does: 'rename', rule: { ...NO_RULE, find: 'a', replace: 'b' } })];
    expect(short(plan([entry('a.txt'), entry('b.txt')], swap))).toEqual(['a.txt > b (2).txt']);
  });
  it('offers no bin where there is none, and no folder where a file is', () => {
    expect(short(plan([entry('a.txt')], [rule([])], { hasBin: false }))).toEqual(['a.txt > !bin']);
    const steps = plan([entry('Documents'), entry('a.pdf')], [rule([{ about: 'ending', text: 'pdf' }], { does: 'sort', template: '{kind}/x' })]);
    expect(steps[0].problem).toContain('There is a file named “Documents”');
  });
  it('tells the app what it saw', () => {
    expect(asked(plan([entry('a.pdf', { size: 5, modified: 7 })], [kinds()]))).toEqual([{ path: `${FOLDER}\\a.pdf`, size: 5, modified: 7, isFolder: false, deed: { does: 'move', to: `${FOLDER}\\Documents\\a.pdf` } }]);
  });
  it('works with the paths of a Mac and of a whole drive', () => {
    const mac: Entry = { path: '/Users/me/Downloads/a.pdf', name: 'a.pdf', isFolder: false, size: 1, modified: NOW };
    expect(plan([mac], [kinds()], { folder: '/Users/me/Downloads' })[0].deed).toEqual({ does: 'move', to: '/Users/me/Downloads/Documents/a.pdf' });
    const root: Entry = { ...mac, path: 'E:\\a.pdf' };
    expect(plan([root], [kinds()], { folder: 'E:\\' })[0].deed).toEqual({ does: 'move', to: 'E:\\Documents\\a.pdf' });
  });
  it('is quick for many files', () => {
    const files = Array.from({ length: 20_000 }, (_, at) => entry(`f${at}.${['pdf', 'jpg', 'exe', 'zip'][at % 4]}`));
    const started = performance.now();
    expect(plan(files, [...PROPOSALS.flatMap(({ rules }) => rules())])).toHaveLength(20_000);
    expect(performance.now() - started).toBeLessThan(3_000);
  });
});

describe('the rules of folders', () => {
  it('begin with proposals that are good', () => {
    for (const { rules, label } of PROPOSALS) expect(rules().every(isGood), label).toBe(true);
    const old = { modified: NOW - 90 * DAY, created: NOW - 90 * DAY };
    const [installers] = PROPOSALS.filter(({ id }) => id === 'installers').map(({ rules }) => rules());
    expect(short(plan([entry('setup.exe', old), entry('new.exe', { ...old, created: NOW }), entry('a.pdf', old)], installers))).toEqual(['setup.exe > bin']);
  });
  it('put a rule above one that fits every file', () => {
    const [all] = PROPOSALS[0].rules();
    const [pictures] = PROPOSALS[1].rules();
    expect(withRules([all], [pictures])).toEqual([pictures, all]);
    expect(withRules([pictures], [all])).toEqual([pictures, all]);
    expect([coveredBy([all, pictures], 1), coveredBy([pictures, all], 1), coveredBy([{ ...all, isOn: false }, pictures], 1)]).toEqual([0, null, null]);
  });
  it('can be read as a sentence', () => {
    expect(wordsOf(rule([{ about: 'ending', text: 'pdf, docx' }, { about: 'size', how: 'larger', amount: 5, unit: 'MB' }], { does: 'sort', template: 'Documents/{year}' }))).toBe('If it ends in .pdf or .docx and it is larger than 5 MB, move it to Documents/{year}');
    expect(wordsOf(rule([], { does: 'move', path: 'D:\\Old files' }))).toBe('Every file: move it to “Old files”');
  });
  it('say what is missing, and what is wrong', () => {
    const { tests } = problemsOf(rule([{ about: 'ending', text: ' ' }, { about: 'changed', how: 'before', days: 0 }, { about: 'folder' }]));
    expect([...tests.keys()]).toEqual([0, 1]);
    expect([tests.get(0)?.isMissing, tests.get(1)?.isMissing]).toEqual([true, undefined]);
    expect(problemsOf(rule([], { does: 'rename', rule: { ...NO_RULE, pattern: '{nmae}' } })).deed?.text).toContain('{nmae}');
  });
  it('are kept, and read again whatever is in the store', () => {
    const rules = [...PROPOSALS.flatMap(({ rules: of }) => of()), rule([{ about: 'folder' }], { does: 'rename', rule: { ...NO_RULE, pattern: '{date} {name}' } })];
    const store = withSet(goodStore(null), { path: 'C:\\Downloads\\', rules, goesBelow: true });
    const again = goodStore(JSON.parse(JSON.stringify(packedStore(store))));
    expect(setOf(again, 'c:\\downloads')).toEqual({ path: 'C:\\Downloads\\', rules, goesBelow: true });
    expect(setOf(again, 'C:\\other').rules).toEqual([]);
    expect(withSet(again, { path: 'C:\\DOWNLOADS', rules: [], goesBelow: true }).size).toBe(0);
    for (const bad of [null, 5, 'x', {}, [null], [{ path: 'a' }], [{ path: 'a', rules: [{}] }]]) expect(goodStore(bad).size).toBe(0);
  });
  it('never fit more than they said when something in them is not known', () => {
    const [known] = PROPOSALS[3].rules();
    const store = goodStore([{ path: 'a', rules: [{ ...known, tests: [...known.tests, { about: 'moon' }] }, known] }]);
    expect(setOf(store, 'a').rules).toEqual([known]);
  });
  it('are for drives only', () => {
    expect(['C:\\a', '\\\\server\\share', '/Users/me', 'ftp://host/a', 'ftps:/h', 'SFTP://h', 'phone://a/b'].map(canTidy)).toEqual([true, true, true, false, false, false, false]);
  });
  it('go along with the settings in a file', () => {
    const sets = packedStore(withSet(new Map(), { path: FOLDER, rules: PROPOSALS[0].rules(), goesBelow: false }));
    const text = settingsFile(DEFAULTS, sets);
    expect(readSettings(text)).toEqual(DEFAULTS);
    expect(packedStore(goodStore((JSON.parse(text) as { tidy: unknown }).tidy))).toEqual(sets);
  });
  it('can be used for another folder', () => {
    const rules = PROPOSALS[0].rules();
    const [copy] = copiesOf(rules);
    expect(copy.id).not.toBe(rules[0].id);
    expect({ ...copy, id: '' }).toEqual({ ...rules[0], id: '' });
  });
});
