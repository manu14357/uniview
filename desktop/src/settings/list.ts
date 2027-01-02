import type { SystemLine } from '../everywhere/useSystemLines';
import { DEFAULTS, goodSettings, type Column, type Settings } from '../state/settings';

/** All settings in words. The page, its search and the way back to the usual ones are made from this list. */

export type SectionId = 'appearance' | 'files' | 'tabs' | 'preview' | 'search' | 'copying' | 'shortcuts' | 'speed' | 'system' | 'about';

export interface SectionWords {
  id: SectionId;
  label: string;
  /** Settings without a line, as they are made with the mouse. They go back to the usual with the others of the section. */
  also?: readonly (keyof Settings)[];
}

export const SECTIONS: readonly SectionWords[] = [
  { id: 'appearance', label: 'Appearance', also: ['sidebarWidth', 'closedSections'] },
  { id: 'files', label: 'Files and folders', also: ['columnWidths'] },
  { id: 'tabs', label: 'Tabs and panes', also: ['paneShare'] },
  { id: 'preview', label: 'Preview', also: ['previewWidth'] },
  { id: 'search', label: 'Search' },
  { id: 'copying', label: 'Copying and deleting' },
  { id: 'shortcuts', label: 'Shortcuts' },
  { id: 'speed', label: 'Speed' },
  { id: 'system', label: 'System' },
  { id: 'about', label: 'About' },
];

type KeysWith<Value> = { [Key in keyof Settings]: Settings[Key] extends Value ? Key : never }[keyof Settings];
type SwitchKey = KeysWith<boolean>;
type NumberKey = KeysWith<number>;
/** Texts of which only some are good, unlike a path or a colour. */
type ChoiceKey = { [Key in keyof Settings]: Settings[Key] extends string ? (string extends Settings[Key] ? never : Key) : never }[keyof Settings];

export interface Option<Value extends string = string> {
  value: Value;
  label: string;
}

/** Lines that are more than one value of the settings: the page knows what belongs to them. */
export type OwnId =
  | 'shortcuts'
  | 'speed-test'
  | 'folder-views'
  | 'open-with'
  | 'usual-program'
  | SystemLine
  | 'known-parts'
  | 'all-names'
  | 'kept-models'
  | 'recent-files'
  | 'settings-file'
  | 'all-usual'
  | 'updates'
  | 'links';

type Control =
  | { kind: 'switch'; id: SwitchKey }
  | { [Key in ChoiceKey]: { kind: 'choice'; id: Key; options: readonly Option<Settings[Key]>[] } }[ChoiceKey]
  | { kind: 'number'; id: NumberKey; least: number; most: number; step: number; unit: string }
  /** `chooses`: what else is set with the folder, so that it is used. */
  | { kind: 'folder'; id: 'startFolder' | 'newTabFolder'; chooses: Partial<Settings> }
  | { kind: 'colour'; id: 'accent' }
  | { kind: 'columns'; id: 'columns' }
  | { kind: 'own'; id: OwnId };

export type Line = {
  section: SectionId;
  label: string;
  text: string;
  /** Other words that somebody could look for. */
  words?: string;
  /** Does nothing while this switch is off. */
  needs?: SwitchKey;
} & Control;

export const COLUMNS: readonly Option<Column>[] = [
  { value: 'modified', label: 'Changed' },
  { value: 'created', label: 'Created' },
  { value: 'kind', label: 'Kind' },
  { value: 'size', label: 'Size' },
];

export const LINES: readonly Line[] = [
  // Appearance
  {
    section: 'appearance',
    kind: 'choice',
    id: 'theme',
    label: 'Look',
    text: 'Light, dark, or the same as the system.',
    words: 'theme mode night bright black white',
    options: [
      { value: 'light', label: 'Light' },
      { value: 'auto', label: 'System' },
      { value: 'dark', label: 'Dark' },
    ],
  },
  { section: 'appearance', kind: 'colour', id: 'accent', label: 'Colour', text: 'For buttons, links and what is selected.', words: 'color accent highlight blue teal green olive amber red pink violet grey gray' },
  {
    section: 'appearance',
    kind: 'choice',
    id: 'density',
    label: 'Space between lines',
    text: 'Compact shows more files at once.',
    words: 'density row height spacing tight',
    options: [
      { value: 'compact', label: 'Compact' },
      { value: 'normal', label: 'Normal' },
      { value: 'roomy', label: 'Roomy' },
    ],
  },
  { section: 'appearance', kind: 'number', id: 'textSize', label: 'Text size', text: 'Of all texts in the window.', words: 'font zoom scale bigger smaller larger letters', least: 80, most: 140, step: 5, unit: '%' },
  { section: 'appearance', kind: 'switch', id: 'hasAnimations', label: 'Animations', text: 'Small movements when something opens or changes.', words: 'motion effects transitions' },
  { section: 'appearance', kind: 'switch', id: 'hasStripes', label: 'Striped lists', text: 'Every other line has a slightly different background.', words: 'stripes rows zebra alternate' },
  { section: 'appearance', kind: 'switch', id: 'hasBasket', label: 'Basket', text: 'A place below the files to collect some from several folders, and then copy, move, pack or send them together.', words: 'collect tray gather' },
  { section: 'appearance', kind: 'switch', id: 'hasCommandBar', label: 'Command bar', text: 'Buttons for copying, renaming and more, above the files.', words: 'toolbar ribbon buttons' },
  { section: 'appearance', kind: 'switch', id: 'hasStatusBar', label: 'Status bar', text: 'How many files there are and how many are selected, below the files.', words: 'bottom footer count' },
  { section: 'appearance', kind: 'switch', id: 'hasSidebar', label: 'Sidebar', text: 'Places, drives and pinned folders at the left.', words: 'navigation tree panel favourites' },

  // Files and folders
  {
    section: 'files',
    kind: 'choice',
    id: 'view',
    label: 'View',
    text: 'How a folder is shown at first.',
    words: 'layout details table icons tiles pictures miller',
    options: [
      { value: 'details', label: 'Details' },
      { value: 'list', label: 'List' },
      { value: 'grid', label: 'Pictures' },
      { value: 'columns', label: 'Columns' },
      { value: 'photos', label: 'Photos' },
    ],
  },
  {
    section: 'files',
    kind: 'choice',
    id: 'gridSize',
    label: 'Size of the pictures',
    text: 'In the view with pictures.',
    words: 'thumbnails icons tiles grid',
    options: [
      { value: 'small', label: 'Small' },
      { value: 'medium', label: 'Medium' },
      { value: 'large', label: 'Large' },
      { value: 'huge', label: 'Huge' },
    ],
  },
  {
    section: 'files',
    kind: 'choice',
    id: 'sort',
    label: 'Order',
    text: 'What files are sorted by at first.',
    words: 'sort by date type',
    options: [
      { value: 'name', label: 'Name' },
      { value: 'modified', label: 'Changed' },
      { value: 'created', label: 'Created' },
      { value: 'kind', label: 'Kind' },
      { value: 'size', label: 'Size' },
    ],
  },
  { section: 'files', kind: 'switch', id: 'isReversed', label: 'Reversed order', text: 'From Z to A, the newest or the largest first.', words: 'sort descending backwards' },
  {
    section: 'files',
    kind: 'choice',
    id: 'thenSort',
    label: 'Then by',
    text: 'What counts among files that are the same in the first order, such as all of one kind.',
    words: 'sort second column order two',
    options: [
      { value: 'name', label: 'Name' },
      { value: 'modified', label: 'Changed' },
      { value: 'created', label: 'Created' },
      { value: 'kind', label: 'Kind' },
      { value: 'size', label: 'Size' },
    ],
  },
  { section: 'files', kind: 'switch', id: 'isThenReversed', label: 'Second order reversed', text: 'Turns only the order of “Then by” around.', words: 'sort second descending backwards' },
  {
    section: 'files',
    kind: 'choice',
    id: 'group',
    label: 'Groups',
    text: 'Puts files that have something in common under one heading.',
    words: 'group by headings date type',
    options: [
      { value: 'none', label: 'None' },
      { value: 'kind', label: 'Kind' },
      { value: 'modified', label: 'Changed' },
      { value: 'size', label: 'Size' },
      { value: 'name', label: 'Name' },
    ],
  },
  { section: 'files', kind: 'switch', id: 'remembersViews', label: 'Remember the view of each folder', text: 'A folder opens the way you last looked at it.', words: 'keep save layout sort' },
  { section: 'files', kind: 'own', id: 'folder-views', label: 'Remembered views', text: 'Forget them, and all folders are shown in the usual view again.', words: 'reset clear layout folders' },
  { section: 'files', kind: 'switch', id: 'foldersFirst', label: 'Folders first', text: 'Folders are above the files, in every order.', words: 'sort top' },
  { section: 'files', kind: 'columns', id: 'columns', label: 'Columns', text: 'What the view Details tells next to the name.', words: 'table heads date modified changed created kind type size' },
  {
    section: 'files',
    kind: 'choice',
    id: 'dates',
    label: 'Dates',
    text: 'In words such as “Yesterday”, short, long, or with the year first.',
    words: 'time format day month year today iso relative',
    options: [
      { value: 'relative', label: 'In words' },
      { value: 'short', label: 'Short' },
      { value: 'long', label: 'Long' },
      { value: 'iso', label: 'Year first' },
    ],
  },
  {
    section: 'files',
    kind: 'choice',
    id: 'sizes',
    label: 'Sizes',
    text: 'In the unit that fits, all in KB, or exact in bytes.',
    words: 'format units kilobytes megabytes mb gb',
    options: [
      { value: 'auto', label: 'Fitting' },
      { value: 'kb', label: 'KB' },
      { value: 'bytes', label: 'Bytes' },
    ],
  },
  { section: 'files', kind: 'switch', id: 'showsHidden', label: 'Hidden files', text: 'Shows files and folders that the system hides.', words: 'invisible dot system' },
  { section: 'files', kind: 'switch', id: 'showsExtensions', label: 'Endings of names', text: 'Shows “valve.stp” and not only “valve”.', words: 'extensions file type suffix' },
  { section: 'files', kind: 'switch', id: 'showsOthers', label: 'Files that UniView cannot show', text: 'They are in the list too, and open with their usual program.', words: 'other unknown unsupported all' },
  { section: 'files', kind: 'switch', id: 'countsFolders', label: 'Sizes of folders', text: 'Counts what is in folders without being asked, on drives of this computer.', words: 'measure calculate folder size' },
  { section: 'files', kind: 'switch', id: 'hasThumbnails', label: 'Pictures of files', text: 'Shows what is in a file instead of a sign for its kind.', words: 'thumbnails previews icons' },
  { section: 'files', kind: 'switch', id: 'networkThumbnails', label: 'Pictures on network drives', text: 'Turn this off if your network is slow.', words: 'thumbnails server share slow', needs: 'hasThumbnails' },
  { section: 'files', kind: 'switch', id: 'hasSystemIcons', label: 'Icons of the system', text: 'For programs, shortcuts and files that UniView has no sign of its own for.', words: 'real windows finder exe lnk app logo' },
  { section: 'files', kind: 'switch', id: 'opensByClick', label: 'Open with one click', text: 'Instead of a double-click.', words: 'single double mouse' },
  { section: 'files', kind: 'switch', id: 'opensInViewer', label: 'Open files in UniView', text: 'In a tab, if UniView can show them. Turned off, all files open with their usual program.', words: 'viewer default double-click program app' },
  { section: 'files', kind: 'switch', id: 'startsPrograms', label: 'Start programs from the address', text: 'Type “code .” or “cmd” in place of a path, and it starts in the folder you are in.', words: 'command line run terminal prompt type bar' },
  { section: 'files', kind: 'switch', id: 'asksBeforePrograms', label: 'Ask before a program starts', text: 'Shows what was typed before it starts.', words: 'command line run address', needs: 'startsPrograms' },

  // Tabs and panes
  {
    section: 'tabs',
    kind: 'choice',
    id: 'startsWith',
    label: 'When UniView starts',
    text: 'Opens Home, the tabs of the last time, or a folder.',
    words: 'startup launch begin session restore',
    options: [
      { value: 'home', label: 'Home' },
      { value: 'session', label: 'Last tabs' },
      { value: 'folder', label: 'A folder' },
    ],
  },
  { section: 'tabs', kind: 'folder', id: 'startFolder', label: 'Folder at the start', text: 'The one that UniView starts with, if you choose a folder above.', words: 'startup launch directory', chooses: { startsWith: 'folder' } },
  {
    section: 'tabs',
    kind: 'choice',
    id: 'newTab',
    label: 'A new tab shows',
    text: 'Home, the folder you are in, or always the same folder.',
    words: 'open',
    options: [
      { value: 'home', label: 'Home' },
      { value: 'same', label: 'This folder' },
      { value: 'folder', label: 'A folder' },
    ],
  },
  { section: 'tabs', kind: 'folder', id: 'newTabFolder', label: 'Folder of new tabs', text: 'The one that new tabs show, if you choose a folder above.', words: 'directory', chooses: { newTab: 'folder' } },
  { section: 'tabs', kind: 'switch', id: 'reusesTabs', label: 'Use open tabs again', text: 'Goes to the tab that already shows a folder instead of opening another one.', words: 'reuse switch same twice' },
  { section: 'tabs', kind: 'switch', id: 'closesTabsByMiddleClick', label: 'Close tabs with the middle button', text: 'A click with the wheel of the mouse closes a tab.', words: 'mouse wheel' },
  { section: 'tabs', kind: 'switch', id: 'panesAbove', label: 'Panes one above the other', text: 'Two panes in a tab are side by side otherwise.', words: 'split dual horizontal vertical' },

  // Preview
  { section: 'preview', kind: 'switch', id: 'hasPreview', label: 'Preview beside the files', text: 'Shows the selected file, without opening it.', words: 'panel pane look' },
  { section: 'preview', kind: 'switch', id: 'hasFileProperties', label: 'Properties beside an open file', text: 'Part number, material, author and what else the file says of itself.', words: 'details information metadata panel' },

  // Search
  { section: 'search', kind: 'switch', id: 'searchesBelow', label: 'Search in the folders below', text: 'Turned off, only the folder you are in is searched.', words: 'subfolders recursive deep' },
  { section: 'search', kind: 'switch', id: 'searchesHidden', label: 'Search hidden files', text: 'Also in folders that the system hides.', words: 'invisible system' },
  { section: 'search', kind: 'number', id: 'mostFound', label: 'Stop after', text: 'A search ends when it has found this many.', words: 'limit maximum results most', least: 100, most: 100_000, step: 1000, unit: 'files' },

  // Copying and deleting
  {
    section: 'copying',
    kind: 'choice',
    id: 'conflict',
    label: 'When a name is taken',
    text: 'What happens with a file when the folder already has one of the same name.',
    words: 'conflict overwrite duplicate existing paste move copy',
    options: [
      { value: 'ask', label: 'Ask' },
      { value: 'both', label: 'Keep both' },
      { value: 'skip', label: 'Skip' },
      { value: 'replace', label: 'Replace' },
    ],
  },
  { section: 'copying', kind: 'switch', id: 'verifies', label: 'Check each copy', text: 'Reads each copy again and compares it with the original. Takes longer.', words: 'verify compare checksum safe' },
  { section: 'copying', kind: 'switch', id: 'asksBeforeTrash', label: 'Ask before moving to the Recycle Bin', text: 'Files can be taken back from there, so UniView does not ask unless you want it to.', words: 'trash bin delete confirm' },
  { section: 'copying', kind: 'switch', id: 'asksOnNetwork', label: 'Ask before moving files on network drives', text: 'Others use them too, and may look for the files in the old place. Deleting there always asks, because there is no Recycle Bin.', words: 'server share confirm trash' },
  { section: 'copying', kind: 'switch', id: 'selectsNew', label: 'Select new files', text: 'After pasting, unpacking or making a folder, the new ones are selected.', words: 'highlight pasted' },
  { section: 'copying', kind: 'switch', id: 'showsJobs', label: 'Show the progress', text: 'A panel in the corner tells how far copying, moving and deleting are.', words: 'jobs panel bar status' },

  // Shortcuts
  { section: 'shortcuts', kind: 'own', id: 'shortcuts', label: 'Shortcuts', text: 'Click the keys of a command to give it others. They take the place of all keys that it had.', words: 'keyboard keys hotkeys bindings' },

  // Speed
  { section: 'speed', kind: 'switch', id: 'showsTimes', label: 'Show times', text: 'Tells in milliseconds how long it took to read a folder or to search.', words: 'ms milliseconds fast duration' },
  { section: 'speed', kind: 'own', id: 'speed-test', label: 'Speed of this computer', text: 'Uses files of its own in a temporary folder, and removes them at the end. Your files are not touched.', words: 'test benchmark measure fast slow ms milliseconds' },

  // System
  { section: 'system', kind: 'own', id: 'keeps-running', label: 'Keep running in the background', text: 'After you close the last window, UniView waits, and the next window is there at once.', words: 'tray notification area menu bar stay open close quit fast start icon' },
  { section: 'system', kind: 'own', id: 'starts-with-system', label: 'Start with the computer', text: 'UniView starts without a window when you log in.', words: 'autostart startup login boot launch windows macos' },
  { section: 'system', kind: 'own', id: 'win-e', label: 'Win+E opens UniView', text: 'Instead of the Explorer. The usual program for folders stays as it is, and turned off, the keys do what they did before.', words: 'windows key shortcut hotkey explorer replace' },
  { section: 'system', kind: 'own', id: 'finder', label: 'Search from everywhere', text: 'Keys that work in every program open a small window, which finds programs, files and folders.', words: 'global hotkey shortcut launcher start apps find anywhere' },
  { section: 'system', kind: 'own', id: 'open-with', label: 'Open with UniView', text: 'Offers UniView when you right-click a file in the Explorer. Your usual programs stay as they are.', words: 'association context menu right-click finder explorer' },
  { section: 'system', kind: 'own', id: 'usual-program', label: 'Usual program', text: 'Choose in the settings of Windows which kinds of files a double-click opens with UniView.', words: 'default apps association' },
  { section: 'system', kind: 'own', id: 'known-parts', label: 'Parts of assemblies', text: 'Parts are taken from the paths in the assembly. When you search your drives for missing ones, only the names and places of CAD files are kept, on this computer.', words: 'index forget clear missing cad' },
  { section: 'search', kind: 'own', id: 'all-names', label: 'Find files on this computer at once', text: 'Keeps the names of all files on the built-in disks, on this computer only, so that a search over all of them takes milliseconds. Not on network drives.', words: 'index everywhere instant names disks' },
  { section: 'system', kind: 'own', id: 'kept-models', label: 'Kept models and pictures', text: 'Large 3D models and the small pictures of files are kept on this computer, so that they are there faster the next time.', words: 'cache clear 3d memory storage thumbnails previews photos' },
  { section: 'system', kind: 'own', id: 'recent-files', label: 'Recent files', text: 'Only the names and places of the files are kept, not the files.', words: 'history forget clear privacy last' },
  { section: 'system', kind: 'own', id: 'settings-file', label: 'Settings as a file', text: 'Save all settings, shortcuts and the rules for tidying up folders, or take them from a file, such as one of another computer.', words: 'export import backup transfer load rules tidy' },
  { section: 'system', kind: 'own', id: 'all-usual', label: 'All settings', text: 'Puts every setting and every shortcut back to the usual.', words: 'reset defaults restore' },

  // About
  { section: 'about', kind: 'own', id: 'updates', label: 'Version', text: 'UniView asks GitHub for a newer version when it starts. It sends nothing about you or your files.', words: 'update upgrade new release number' },
  { section: 'about', kind: 'own', id: 'links', label: 'UniView on GitHub', text: 'The source, what is new, and the place to report a problem.', words: 'help website bug issue licence license mit open source' },
];

/** The words for the system, where both have their own. */
export const inWordsOf = (text: string, isMac: boolean) => (isMac ? text.replaceAll('Recycle Bin', 'Trash').replaceAll('Explorer', 'Finder') : text);

const SEARCHED = new Map<Line, string>(
  LINES.map((line) => {
    const section = SECTIONS.find(({ id }) => id === line.section);
    const options: readonly Option[] = line.kind === 'choice' ? line.options : [];
    return [line, `${line.label} ${line.text} ${options.map(({ label }) => label).join(' ')} ${line.words ?? ''} ${section?.label ?? ''}`.toLowerCase()];
  }),
);

/** The settings that have all of these words somewhere, in the order of the page. All of them for no words. */
export function findSettings(words: string): Line[] {
  const wanted = words.toLowerCase().split(/\s+/).filter(Boolean);
  return LINES.filter((line) => wanted.every((word) => SEARCHED.get(line)?.includes(word)));
}

/** All settings that belong to a section, also those without a line. */
export function settingsOf(section: SectionId): (keyof Settings)[] {
  const lines = LINES.filter((line) => line.section === section && line.id in DEFAULTS).map(({ id }) => id as keyof Settings);
  return [...lines, ...(SECTIONS.find(({ id }) => id === section)?.also ?? [])];
}

export const usualOf = (section: SectionId) => Object.fromEntries(settingsOf(section).map((key) => [key, DEFAULTS[key]])) as unknown as Partial<Settings>;

export const isUsual = (section: SectionId, settings: Settings) => settingsOf(section).every((key) => JSON.stringify(settings[key]) === JSON.stringify(DEFAULTS[key]));

// ── Colours ────────────────────────────────────────────────────────────────

/** White can be read on each of them, and each on white. Empty is the colour of UniView. */
export const ACCENTS: readonly Option[] = [
  { value: '', label: 'Blue of UniView' },
  { value: '#0f766e', label: 'Teal' },
  { value: '#15803d', label: 'Green' },
  { value: '#4d7c0f', label: 'Olive' },
  { value: '#b45309', label: 'Amber' },
  { value: '#dc2626', label: 'Red' },
  { value: '#db2777', label: 'Pink' },
  { value: '#7c3aed', label: 'Violet' },
  { value: '#64748b', label: 'Grey' },
];

/** How much white a colour gets on dark ground; settings.css has the same number. */
const WHITE_IN_DARK = 0.35;

/** The chosen colour as `--accent` needs it: lighter on dark ground, where the text on it is dark. Empty stays empty. */
export function accentIn(accent: string, theme: 'light' | 'dark'): string {
  if (theme === 'light' || !/^#[0-9a-f]{6}$/i.test(accent)) return accent;
  const parts = [1, 3, 5].map((at) => parseInt(accent.slice(at, at + 2), 16));
  return `#${parts.map((part) => Math.round(part + (255 - part) * WHITE_IN_DARK).toString(16).padStart(2, '0')).join('')}`;
}

// ── Settings as a file ─────────────────────────────────────────────────────

/** `tidy`: the rules that tidy up folders, which are no settings but go along with them. */
export const settingsFile = (settings: Settings, tidy?: readonly unknown[]) => `${JSON.stringify({ app: 'UniView', settings, ...(tidy?.length ? { tidy } : {}) }, null, 2)}\n`;

/** The settings in a file, each of them good; `null` if it is another kind of file. */
export function readSettings(text: string): Settings | null {
  let content: unknown;
  try {
    content = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof content !== 'object' || content === null || !('app' in content) || content.app !== 'UniView') return null;
  if (!('settings' in content) || typeof content.settings !== 'object' || content.settings === null) return null;
  return goodSettings(content.settings);
}
