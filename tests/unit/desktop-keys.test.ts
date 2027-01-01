import { describe, expect, it } from 'vitest';
import { commandFor, duplicates, isTyping, keysFor, keysOf, shownKeys, USUAL_KEYS } from '../../desktop/src/state/keys';

type Held = 'ctrl' | 'alt' | 'shift' | 'meta' | 'altGraph';
const press = (key: string, code: string, ...held: Held[]) => ({
  key,
  code,
  ctrlKey: held.includes('ctrl'),
  altKey: held.includes('alt'),
  shiftKey: held.includes('shift'),
  metaKey: held.includes('meta'),
  getModifierState: (name: string) => name === 'AltGraph' && held.includes('altGraph'),
});

describe('the keys that are pressed', () => {
  it.each([
    ['Ctrl+Shift+C', press('C', 'KeyC', 'ctrl', 'shift')],
    ['Alt+Up', press('ArrowUp', 'ArrowUp', 'alt')],
    ['F2', press('F2', 'F2')],
    ['Shift+Delete', press('Delete', 'Delete', 'shift')],
    ['Space', press(' ', 'Space')],
    ['Ctrl+,', press(',', 'Comma', 'ctrl')],
    ['Ctrl+Shift+`', press('~', 'Backquote', 'ctrl', 'shift')],
    ['Ctrl+Shift+`', press('Dead', 'Backquote', 'ctrl', 'shift')],
    ['Ctrl+=', press('+', 'NumpadAdd', 'ctrl')],
    ['Ctrl+Shift+=', press('+', 'Equal', 'ctrl', 'shift')],
    ['Home', press('Home', 'Numpad7')],
    ['7', press('7', 'Numpad7')],
  ])('are %s', (keys, event) => expect(keysOf(event, false)).toBe(keys));

  it('are the same on other keyboards', () => {
    // Shift and 1 on a German and on a French one.
    expect(keysOf(press('!', 'Digit1', 'ctrl', 'shift'), false)).toBe('Ctrl+Shift+1');
    expect(keysOf(press('&', 'Digit1', 'ctrl'), false)).toBe('Ctrl+1');
    // A letter is where it is printed, and not where it is on an English one.
    expect(keysOf(press('a', 'KeyQ', 'ctrl'), false)).toBe('Ctrl+A');
    expect(keysOf(press('z', 'KeyY', 'ctrl'), false)).toBe('Ctrl+Z');
    expect(keysOf(press('-', 'Slash', 'ctrl'), false)).toBe('Ctrl+-');
    expect(keysOf(press(',', 'KeyM', 'ctrl'), false)).toBe('Ctrl+,');
    // Russian.
    expect(keysOf(press('с', 'KeyC', 'ctrl'), false)).toBe('Ctrl+C');
  });

  it('are none while only Ctrl is held, or a sign is typed with AltGr', () => {
    expect(keysOf(press('Control', 'ControlLeft', 'ctrl'), false)).toBe('');
    expect(keysOf(press('@', 'KeyQ', 'ctrl', 'alt', 'altGraph'), false)).toBe('');
    expect(keysOf(press('q', 'KeyQ', 'ctrl', 'alt'), false)).toBe('Ctrl+Alt+Q');
  });

  it('have Command for Ctrl on a Mac', () => {
    expect(keysOf(press('c', 'KeyC', 'meta'), true)).toBe('Ctrl+C');
    expect(keysOf(press('Tab', 'Tab', 'ctrl', 'shift'), true)).toBe('Control+Shift+Tab');
    // Option makes another letter of it.
    expect(keysOf(press('π', 'KeyP', 'alt'), true)).toBe('Alt+P');
    expect(keysOf(press('c', 'KeyC', 'meta'), false)).toBe('Meta+C');
  });
});

describe('the commands for keys', () => {
  it('are the usual ones', () => {
    expect(commandFor('Ctrl+C', {}, false)).toBe('copy');
    expect(commandFor('Ctrl+Shift+Z', {}, false)).toBe('redo');
    expect(commandFor('Ctrl+Alt+Q', {}, false)).toBeNull();
    expect(commandFor('', { copy: '' }, false)).toBeNull();
  });
  it('are those of the Finder on a Mac', () => {
    const on = (isMac: boolean) => ['Ctrl+Backspace', 'Ctrl+Up', 'Ctrl+Down', 'Ctrl+[', 'Ctrl+]'].map((keys) => commandFor(keys, {}, isMac));
    expect(on(true)).toEqual(['trash', 'up', 'open', 'back', 'forward']);
    expect(on(false)).toEqual([null, null, null, null, null]);
    expect(keysFor('trash', {}, true)).toEqual(['Ctrl+Backspace', 'Delete']);
  });
  it('are those that the user chose', () => {
    const shortcuts = { 'copy-name': 'Ctrl+C', copy: 'Ctrl+Alt+C', paste: '' };
    expect(commandFor('Ctrl+C', shortcuts, false)).toBe('copy-name');
    expect(commandFor('Ctrl+Alt+C', shortcuts, false)).toBe('copy');
    expect(commandFor('Ctrl+V', shortcuts, false)).toBeNull();
    expect([keysFor('copy', shortcuts, false), keysFor('paste', shortcuts, true), keysFor('nothing', {}, false)]).toEqual([['Ctrl+Alt+C'], [], []]);
  });
  it('have no keys twice, until the user gives some', () => {
    expect(duplicates({})).toEqual({});
    expect(duplicates({}, true)).toEqual({});
    expect(duplicates({ pack: 'Ctrl+C' })).toEqual({ 'Ctrl+C': ['copy', 'pack'] });
    expect(duplicates({ pack: 'Ctrl+C', copy: '' })).toEqual({});
  });
  it('are written as `keysOf` tells them', () => {
    for (const keys of Object.values(USUAL_KEYS).flat()) expect(keys).toMatch(/^(Ctrl\+)?(Alt\+)?(Shift\+)?([A-Z0-9]|F\d+|[A-Z][a-z]+|[-=,`])$/);
  });
});

it('shows keys as menus do', () => {
  expect(shownKeys('Ctrl+Shift+C', false)).toBe('Ctrl+Shift+C');
  expect(shownKeys('Alt+Left', false)).toBe('Alt+←');
  expect(shownKeys('Ctrl+Shift+C', true)).toBe('⇧⌘C');
  expect(shownKeys('Ctrl+Alt+Backspace', true)).toBe('⌥⌘⌫');
  expect(shownKeys('Ctrl+=', true)).toBe('⌘=');
});

it('knows fields that take letters', () => {
  const field = (about: object) => isTyping(about as unknown as EventTarget);
  expect(field({ tagName: 'INPUT', type: 'search' })).toBe(true);
  expect(field({ tagName: 'TEXTAREA' })).toBe(true);
  expect(field({ tagName: 'DIV', isContentEditable: true })).toBe(true);
  expect(field({ tagName: 'INPUT', type: 'checkbox' })).toBe(false);
  expect(field({ tagName: 'DIV', isContentEditable: false })).toBe(false);
  expect(isTyping(null)).toBe(false);
});
