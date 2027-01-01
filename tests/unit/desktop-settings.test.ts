import { describe, expect, it } from 'vitest';
import { answerTo, findCommands, othersWith, withKeys, withoutKeys, withUsual, type Command } from '../../desktop/src/settings/commandKeys';
import { ACCENTS, accentIn, findSettings, inWordsOf, isUsual, LINES, readSettings, SECTIONS, settingsFile, settingsOf, usualOf } from '../../desktop/src/settings/list';
import { keysFor } from '../../desktop/src/state/keys';
import { DEFAULTS, goodSettings, type Settings } from '../../desktop/src/state/settings';

const ids = (words: string) => findSettings(words).map(({ id }) => id);

describe('the list of settings', () => {
  it('has each setting once, and a line for each that is not made with the mouse', () => {
    const all = SECTIONS.flatMap(({ id }) => settingsOf(id));
    expect([...all].sort()).toEqual(Object.keys(DEFAULTS).sort());
    const withoutLine = Object.keys(DEFAULTS).filter((key) => !LINES.some(({ id }) => id === key));
    expect(withoutLine.sort()).toEqual(['closedSections', 'columnWidths', 'paneShare', 'previewWidth', 'sidebarWidth']);
    expect(new Set(LINES.map(({ id }) => id)).size).toBe(LINES.length);
  });

  it('has words for each, and something in every section', () => {
    expect(LINES.filter(({ label, text }) => !label || !/[.]$/.test(text)).map(({ id }) => id)).toEqual([]);
    expect(SECTIONS.filter(({ id }) => !LINES.some(({ section }) => section === id))).toEqual([]);
  });

  it('offers only what the settings take', () => {
    for (const line of LINES) {
      const take = (value: unknown) => goodSettings({ [line.id]: value })[line.id as keyof Settings];
      if (line.kind === 'choice') {
        for (const { value } of line.options) expect([line.id, take(value)]).toEqual([line.id, value]);
        expect(line.options.map(({ value }) => value as string)).toContain(DEFAULTS[line.id]);
      }
      if (line.kind === 'number') expect([take(line.least - 1), take(line.most + 1)]).toEqual([line.least, line.most]);
      if (line.kind === 'colour') for (const { value } of ACCENTS) expect(take(value)).toBe(value);
    }
  });

  it('finds them by their words, their choices and by what else they are called', () => {
    expect(ids('dark')).toContain('theme');
    expect(ids('  THUMBNAILS network ')).toEqual(['networkThumbnails']);
    expect(ids('extensions')).toContain('showsExtensions');
    expect(ids('export')).toEqual(['settings-file']);
    expect(ids('trash confirm')).toEqual(['asksBeforeTrash', 'asksOnNetwork']);
    expect(ids('nothing like that')).toEqual([]);
    expect(findSettings(' ')).toHaveLength(LINES.length);
  });

  it('puts one section back and leaves the others', () => {
    const changed: Settings = { ...DEFAULTS, theme: 'dark', sidebarWidth: 300, view: 'details' };
    expect(isUsual('appearance', changed)).toBe(false);
    const after = { ...changed, ...usualOf('appearance') };
    expect(isUsual('appearance', after)).toBe(true);
    expect([after.theme, after.sidebarWidth, after.view]).toEqual(['auto', 224, 'details']);
    expect(usualOf('about')).toEqual({});
  });

  it('uses the words of the system', () => {
    expect(inWordsOf('In the Explorer, to the Recycle Bin.', true)).toBe('In the Finder, to the Trash.');
    expect(inWordsOf('In the Explorer, to the Recycle Bin.', false)).toBe('In the Explorer, to the Recycle Bin.');
  });
});

describe('the colours', () => {
  const light = (colour: string) => {
    const [red, green, blue] = [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16) / 255).map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  };
  const contrast = (a: string, b: string) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);

  it('can be read on light and on dark ground, and so can the text on them', () => {
    for (const { value, label } of ACCENTS.filter((accent) => accent.value)) {
      expect(contrast(accentIn(value, 'light'), '#ffffff'), label).toBeGreaterThanOrEqual(4.5);
      // The ground and the text on buttons of app.css.
      expect(contrast(accentIn(value, 'dark'), '#12161d'), label).toBeGreaterThanOrEqual(4.5);
      expect(contrast(accentIn(value, 'dark'), '#0b0e14'), label).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('leaves the colour of UniView to the page', () => expect([accentIn('', 'dark'), accentIn('', 'light')]).toEqual(['', '']));
});

describe('settings as a file', () => {
  it('come back as they were', () => {
    const settings: Settings = { ...DEFAULTS, theme: 'dark', accent: '#0f766e', shortcuts: { copy: 'Ctrl+J', paste: '' }, columns: ['size'] };
    expect(readSettings(settingsFile(settings))).toEqual(settings);
  });

  it('are cleaned, and other files are refused', () => {
    expect(readSettings(JSON.stringify({ app: 'UniView', settings: { theme: 'pink', textSize: 9000, view: 'list', other: 1 } }))).toEqual({ ...DEFAULTS, textSize: 140, view: 'list' });
    for (const text of ['', 'hello', 'null', '[]', '{}', '{"app":"UniView"}', '{"app":"UniView","settings":null}', '{"settings":{}}']) expect(readSettings(text)).toBeNull();
  });
});

describe('the keys of commands', () => {
  const command = (id: string, label: string): Command => ({ id, label, keys: '', usual: '' });
  const copy = command('copy', 'Copy');
  const refresh = command('refresh', 'Look again for files');
  const pin = command('pin', 'Pin the folder');
  const all = [copy, refresh, pin];

  it('are kept only where they differ', () => {
    expect(withKeys({}, copy, 'Ctrl+J', false)).toEqual({ copy: 'Ctrl+J' });
    expect(withKeys({ copy: 'Ctrl+J', pin: 'F8' }, copy, 'Ctrl+C', false)).toEqual({ pin: 'F8' });
    expect(withKeys({}, copy, '', false)).toEqual({ copy: '' });
    expect(withKeys({ pin: 'F8' }, pin, '', false)).toEqual({});
    expect(withUsual({ copy: '', pin: 'F8' }, copy)).toEqual({ pin: 'F8' });
  });

  it('can be taken from another command, which keeps its other keys', () => {
    expect(othersWith('Ctrl+R', pin, all, {}, false)).toEqual([refresh]);
    expect(othersWith('Ctrl+R', refresh, all, {}, false)).toEqual([]);
    const without = withoutKeys({}, [refresh], 'Ctrl+R', false);
    expect(without).toEqual({ refresh: 'F5' });
    expect(withKeys(without, pin, 'Ctrl+R', false)).toEqual({ refresh: 'F5', pin: 'Ctrl+R' });
    expect(withoutKeys({}, [copy], 'Ctrl+C', false)).toEqual({ copy: '' });
    // A Mac has its own ones besides.
    const trash = command('trash', 'Delete');
    expect(keysFor('trash', {}, true).length).toBeGreaterThan(1);
    expect(withoutKeys({}, [trash], 'Delete', true)).toEqual({ trash: 'Ctrl+Backspace' });
  });

  it('are found by the command and by the keys', () => {
    expect(findCommands('files look', all, {}, false)).toEqual([refresh]);
    expect(findCommands('ctrl+c', all, {}, false)).toEqual([copy]);
    expect(findCommands('⌘C', all, {}, true)).toEqual([copy]);
    expect(findCommands('nothing', all, {}, false)).toEqual([]);
  });

  it('are taken when they are whole', () => {
    const press = (key: string, more: Partial<KeyboardEvent> = {}) => answerTo({ key, ctrlKey: false, altKey: false, metaKey: false, ...more });
    expect(press('Control', { ctrlKey: true })).toBe('wait');
    expect([press('Escape'), press('Tab')]).toEqual(['stop', 'stop']);
    expect([press('F8'), press(' '), press('Delete'), press('j', { ctrlKey: true }), press('Tab', { ctrlKey: true })]).toEqual(['take', 'take', 'take', 'take', 'take']);
    expect(press('j')).toHaveProperty('problem');
  });
});
