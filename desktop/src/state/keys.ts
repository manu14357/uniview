/** All commands that can have keys, and the keys they usually have. `Ctrl` is Command on a Mac. */
export const USUAL_KEYS: Record<string, string[]> = {
  open: ['Enter'],
  'open-tab': ['Ctrl+Enter'],
  'open-pane': [],
  'open-elsewhere': [],
  'open-with': [],
  'quick-look': ['Space'],
  cut: ['Ctrl+X'],
  copy: ['Ctrl+C'],
  paste: ['Ctrl+V'],
  duplicate: ['Ctrl+D'],
  'copy-path': ['Ctrl+Shift+C'],
  'copy-name': [],
  rename: ['F2'],
  'rename-many': [],
  trash: ['Delete'],
  delete: ['Shift+Delete'],
  'new-folder': ['Ctrl+Shift+N'],
  'new-file': [],
  undo: ['Ctrl+Z'],
  redo: ['Ctrl+Y', 'Ctrl+Shift+Z'],
  'select-all': ['Ctrl+A'],
  'select-none': [],
  'select-others': ['Ctrl+Shift+A'],
  'select-same': ['Ctrl+S'],
  pack: [],
  extract: [],
  'extract-here': [],
  nearby: [],
  'add-server': [],
  basket: [],
  'add-to-basket': ['Ctrl+Shift+B'],
  'disk-use': [],
  duplicates: [],
  tidy: [],
  receive: [],
  share: [],
  'system-menu': ['Alt+Shift+F10'],
  reveal: [],
  terminal: ['Ctrl+Shift+`'],
  properties: ['Alt+Enter'],
  measure: [],
  pin: [],
  refresh: ['F5', 'Ctrl+R'],
  'view-details': ['Ctrl+Shift+1'],
  'view-list': ['Ctrl+Shift+2'],
  'view-grid': ['Ctrl+Shift+3'],
  'view-columns': ['Ctrl+Shift+4'],
  'view-photos': ['Ctrl+Shift+5'],
  // `+` needs Shift on many keyboards.
  larger: ['Ctrl+=', 'Ctrl+Shift+='],
  smaller: ['Ctrl+-'],
  sort: [],
  group: [],
  'toggle-hidden': ['Ctrl+H'],
  'toggle-preview': ['Alt+P'],
  'toggle-sidebar': ['Ctrl+B'],
  'toggle-details': ['Ctrl+I'],
  back: ['Alt+Left'],
  forward: ['Alt+Right'],
  up: ['Alt+Up', 'Backspace'],
  home: ['Alt+Home'],
  address: ['Ctrl+L', 'Alt+D'],
  search: ['Ctrl+F', 'Ctrl+E'],
  'find-everywhere': ['Ctrl+Shift+F'],
  'new-tab': ['Ctrl+T'],
  'new-window': ['Ctrl+N'],
  'tab-to-window': [],
  'close-tab': ['Ctrl+W'],
  'reopen-tab': ['Ctrl+Shift+T'],
  'duplicate-tab': ['Ctrl+Shift+K'],
  'next-tab': ['Ctrl+Tab'],
  'previous-tab': ['Ctrl+Shift+Tab'],
  'save-group': [],
  'open-group': [],
  split: ['Ctrl+Shift+D'],
  'other-pane': ['F6'],
  'swap-panes': [],
  'copy-other': ['Shift+F5'],
  'move-other': ['Shift+F6'],
  compare: ['Shift+F2'],
  'open-files': ['Ctrl+O'],
  palette: ['Ctrl+Shift+P', 'F1'],
  settings: ['Ctrl+,'],
  'full-screen': ['F11'],
};

/** What a Mac has besides, as its users know it. `Control` is the key of that name there. */
const MAC_KEYS: Record<string, string[]> = {
  open: ['Ctrl+Down'],
  trash: ['Ctrl+Backspace'],
  delete: ['Ctrl+Alt+Backspace'],
  up: ['Ctrl+Up'],
  back: ['Ctrl+['],
  forward: ['Ctrl+]'],
  // The system takes Command+H and Command+Tab for itself.
  'toggle-hidden': ['Ctrl+Shift+.'],
  'next-tab': ['Control+Tab'],
  'previous-tab': ['Control+Shift+Tab'],
  'full-screen': ['Ctrl+Control+F'],
};

export const macKeys = (id: string): string[] => MAC_KEYS[id] ?? [];

/** The keys of a command: the user's own, or the usual ones. The first is the one to show. */
export function keysFor(id: string, shortcuts: Record<string, string>, isMac: boolean): string[] {
  if (Object.hasOwn(shortcuts, id)) return shortcuts[id] ? [shortcuts[id]] : [];
  const usual = USUAL_KEYS[id] ?? [];
  return isMac ? [...macKeys(id), ...usual] : usual;
}

/** The command that keys stand for. What the user chose comes before what is usual. */
export function commandFor(keys: string, shortcuts: Record<string, string>, isMac: boolean): string | null {
  if (!keys) return null;
  const own = Object.keys(shortcuts).find((id) => shortcuts[id] === keys);
  return own ?? Object.keys(USUAL_KEYS).find((id) => keysFor(id, shortcuts, isMac).includes(keys)) ?? null;
}

/** Keys that more than one command has, with the ids of these. */
export function duplicates(shortcuts: Record<string, string>, isMac = false): Record<string, string[]> {
  const users = new Map<string, string[]>();
  for (const id of new Set([...Object.keys(USUAL_KEYS), ...Object.keys(shortcuts)])) {
    for (const keys of keysFor(id, shortcuts, isMac)) users.set(keys, [...(users.get(keys) ?? []), id]);
  }
  return Object.fromEntries([...users].filter(([, ids]) => ids.length > 1));
}

/** By where a key is, for those whose sign depends on the keyboard and on Shift. */
const BY_PLACE: Record<string, string> = {
  Minus: '-',
  Equal: '=',
  BracketLeft: '[',
  BracketRight: ']',
  Backslash: '\\',
  Semicolon: ';',
  Quote: "'",
  Backquote: '`',
  Comma: ',',
  Period: '.',
  Slash: '/',
  NumpadAdd: '=',
  NumpadSubtract: '-',
  NumpadMultiply: '*',
  NumpadDivide: '/',
};
const SIGNS = new Set(Object.values(BY_PLACE));
const NAMES: Record<string, string> = { ' ': 'Space', ArrowLeft: 'Left', ArrowRight: 'Right', ArrowUp: 'Up', ArrowDown: 'Down', '+': '=' };
const NO_KEYS = new Set(['Shift', 'Control', 'Alt', 'AltGraph', 'Meta', 'OS', 'CapsLock', 'NumLock', 'ScrollLock', 'Fn', 'Process', 'Unidentified']);

type PressedKeys = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey' | 'getModifierState'>;

function keyOf({ key, code, shiftKey }: PressedKeys): string {
  if (NO_KEYS.has(key)) return '';
  if (/^[a-z]$/i.test(key)) return key.toUpperCase();
  // `Delete`, `F2`; and the number pad without Num Lock.
  if (key.length > 1 && key !== 'Dead') return NAMES[key] ?? key;
  const [, digit = ''] = /^(?:Digit|Numpad)(\d)$/.exec(code) ?? [];
  if (digit) return digit;
  // Without Shift a sign is what is printed on the key, wherever that is.
  const name = NAMES[key] ?? key;
  if (name === 'Space' || (!shiftKey && SIGNS.has(name))) return name;
  // Other scripts, and what Option makes of letters on a Mac.
  const [, letter = ''] = /^Key([A-Z])$/.exec(code) ?? [];
  return letter || (BY_PLACE[code] ?? (key === 'Dead' ? '' : name.toUpperCase()));
}

/** What is pressed, such as `Ctrl+Shift+C`, `Alt+Up` or `F2`. Empty for what only types or is no key by itself. */
export function keysOf(event: PressedKeys, isMac: boolean): string {
  // AltGr makes signs such as `@`, and Windows says Ctrl and Alt for it.
  if (!isMac && event.getModifierState('AltGraph')) return '';
  const key = keyOf(event);
  if (!key) return '';
  const held = [
    (isMac ? event.metaKey : event.ctrlKey) && 'Ctrl',
    isMac && event.ctrlKey && 'Control',
    !isMac && event.metaKey && 'Meta',
    event.altKey && 'Alt',
    event.shiftKey && 'Shift',
  ];
  return [...held.filter(Boolean), key].join('+');
}

const ARROWS: Record<string, string> = { Left: '←', Right: '→', Up: '↑', Down: '↓' };
const MAC_SIGNS: Record<string, string> = { Enter: '↩', Backspace: '⌫', Delete: '⌦', Tab: '⇥', Escape: '⎋', Home: '↖', End: '↘', PageUp: '⇞', PageDown: '⇟' };
/** In the order in which a Mac shows them. */
const MAC_HELD: [name: string, sign: string][] = [
  ['Control', '⌃'],
  ['Alt', '⌥'],
  ['Shift', '⇧'],
  ['Ctrl', '⌘'],
];

/** As menus show them: `Ctrl+Shift+C`, and `⇧⌘C` on a Mac. */
export function shownKeys(keys: string, isMac: boolean): string {
  const pieces = keys.split('+');
  const key = pieces.pop() ?? '';
  const sign = ARROWS[key] ?? (isMac ? MAC_SIGNS[key] : undefined) ?? key;
  if (!isMac) return [...pieces, sign].join('+');
  return MAC_HELD.filter(([name]) => pieces.includes(name)).map(([, held]) => held).join('') + sign;
}

/** Fields that take letters. A button or a check box does not. */
const NO_TEXT = new Set(['button', 'checkbox', 'color', 'file', 'image', 'radio', 'range', 'reset', 'submit']);

/** Whether keys go to a field, and are no commands. */
export function isTyping(target: EventTarget | null): boolean {
  const element = target as Partial<HTMLInputElement> | null;
  const tag = element?.tagName?.toLowerCase();
  if (tag === 'input') return !NO_TEXT.has(element?.type ?? 'text');
  return tag === 'textarea' || tag === 'select' || element?.isContentEditable === true;
}
