import type { Conflict, GridSize, GroupKey, SortKey, View } from '../types';

export type Theme = 'light' | 'auto' | 'dark';
export type Column = 'modified' | 'created' | 'kind' | 'size';

/** All that the user can choose. A new one gets a default here, and a line in src/settings. */
export interface Settings {
  // Appearance
  theme: Theme;
  /** A colour such as `#2563eb`, or empty for that of UniView. */
  accent: string;
  density: 'compact' | 'normal' | 'roomy';
  /** In percent. */
  textSize: number;
  hasAnimations: boolean;
  hasStripes: boolean;
  hasCommandBar: boolean;
  hasStatusBar: boolean;
  hasSidebar: boolean;
  sidebarWidth: number;
  /** Headings of the sidebar that are closed. */
  closedSections: string[];
  // Files and folders
  view: View;
  sort: SortKey;
  isReversed: boolean;
  /** What counts where the first one is the same. */
  thenSort: SortKey;
  isThenReversed: boolean;
  group: GroupKey;
  gridSize: GridSize;
  /** Each folder keeps the view it was last shown in. */
  remembersViews: boolean;
  foldersFirst: boolean;
  showsHidden: boolean;
  showsExtensions: boolean;
  /** Files that the viewer cannot open. */
  showsOthers: boolean;
  columns: Column[];
  columnWidths: Record<Column | 'name', number>;
  dates: 'relative' | 'short' | 'long' | 'iso';
  sizes: 'auto' | 'kb' | 'bytes';
  /** Counts what is in folders without being asked, on drives of this computer. */
  countsFolders: boolean;
  hasThumbnails: boolean;
  /** Programs, shortcuts and files that UniView has no sign for are shown with the icon of the system. */
  hasSystemIcons: boolean;
  networkThumbnails: boolean;
  /** Opens with one click instead of two. */
  opensByClick: boolean;
  /** Files that the viewer knows open in a tab of it; otherwise all open with their usual program. */
  opensInViewer: boolean;
  /** A program that is typed for the address starts in the folder, and whether that is asked before. */
  startsPrograms: boolean;
  asksBeforePrograms: boolean;
  // Tabs and panes
  startsWith: 'home' | 'session' | 'folder';
  startFolder: string;
  newTab: 'home' | 'same' | 'folder';
  newTabFolder: string;
  /** Goes to the tab that already shows a place. */
  reusesTabs: boolean;
  closesTabsByMiddleClick: boolean;
  panesAbove: boolean;
  /** Of the first of two panes, in percent. */
  paneShare: number;
  // Preview
  hasPreview: boolean;
  previewWidth: number;
  hasFileProperties: boolean;
  /** Files collected from several folders, below the files. */
  hasBasket: boolean;
  // Search
  searchesBelow: boolean;
  searchesHidden: boolean;
  mostFound: number;
  // Copying and deleting
  conflict: Conflict;
  verifies: boolean;
  asksBeforeTrash: boolean;
  /** Before files are moved on a network drive, which others use too. */
  asksOnNetwork: boolean;
  selectsNew: boolean;
  showsJobs: boolean;
  // About the app
  showsTimes: boolean;
  /** Changed shortcuts, by command: `copy: 'Ctrl+C'`; empty for none. */
  shortcuts: Record<string, string>;
}

export const DEFAULTS: Settings = {
  theme: 'auto',
  accent: '',
  density: 'normal',
  textSize: 100,
  hasAnimations: true,
  hasStripes: false,
  hasCommandBar: true,
  hasStatusBar: true,
  hasSidebar: true,
  sidebarWidth: 224,
  closedSections: [],
  view: 'grid',
  sort: 'name',
  isReversed: false,
  thenSort: 'name',
  isThenReversed: false,
  group: 'none',
  gridSize: 'medium',
  remembersViews: true,
  foldersFirst: true,
  showsHidden: false,
  showsExtensions: true,
  showsOthers: true,
  columns: ['modified', 'kind', 'size'],
  columnWidths: { name: 320, modified: 150, created: 150, kind: 160, size: 90 },
  dates: 'relative',
  sizes: 'auto',
  countsFolders: false,
  hasThumbnails: true,
  hasSystemIcons: true,
  networkThumbnails: true,
  opensByClick: false,
  opensInViewer: true,
  startsPrograms: true,
  asksBeforePrograms: true,
  startsWith: 'home',
  startFolder: '',
  newTab: 'home',
  newTabFolder: '',
  reusesTabs: false,
  closesTabsByMiddleClick: true,
  panesAbove: false,
  paneShare: 50,
  hasPreview: true,
  previewWidth: 360,
  hasFileProperties: false,
  hasBasket: false,
  searchesBelow: true,
  searchesHidden: false,
  mostFound: 10_000,
  conflict: 'ask',
  verifies: false,
  asksBeforeTrash: false,
  asksOnNetwork: true,
  selectsNew: true,
  showsJobs: true,
  showsTimes: true,
  shortcuts: {},
};

/** The values that a setting can have, where not every one of its type is good. */
const CHOICES: { [K in keyof Settings]?: readonly Settings[K][] } = {
  theme: ['light', 'auto', 'dark'],
  density: ['compact', 'normal', 'roomy'],
  view: ['details', 'grid', 'list', 'columns', 'photos'],
  sort: ['name', 'modified', 'created', 'kind', 'size'],
  thenSort: ['name', 'modified', 'created', 'kind', 'size'],
  group: ['none', 'kind', 'modified', 'size', 'name'],
  gridSize: ['small', 'medium', 'large', 'huge'],
  dates: ['relative', 'short', 'long', 'iso'],
  sizes: ['auto', 'kb', 'bytes'],
  startsWith: ['home', 'session', 'folder'],
  newTab: ['home', 'same', 'folder'],
  conflict: ['ask', 'replace', 'skip', 'both'],
};
const RANGES: { [K in keyof Settings]?: readonly [least: number, most: number] } = {
  textSize: [80, 140],
  sidebarWidth: [160, 480],
  paneShare: [20, 80],
  previewWidth: [240, 900],
  mostFound: [100, 100_000],
};
const COLUMNS: readonly Column[] = ['modified', 'created', 'kind', 'size'];

/** Settings from the store, whatever is in it: each one that is not good is the default. */
export function goodSettings(kept: unknown): Settings {
  const given = (typeof kept === 'object' && kept !== null ? kept : {}) as Record<string, unknown>;
  const good = { ...DEFAULTS } as unknown as Record<string, unknown>;
  for (const [key, usual] of Object.entries(DEFAULTS)) {
    const value = given[key];
    const name = key as keyof Settings;
    if (typeof value !== typeof usual || value === null || Array.isArray(value) !== Array.isArray(usual)) continue;
    const choices = CHOICES[name] as readonly unknown[] | undefined;
    if (choices && !choices.includes(value)) continue;
    const range = RANGES[name];
    if (range) good[key] = Math.min(Math.max(Number.isFinite(value) ? (value as number) : (usual as number), range[0]), range[1]);
    else good[key] = value;
  }
  const settings = good as unknown as Settings;
  settings.accent = /^#[0-9a-f]{6}$/i.test(settings.accent) ? settings.accent : '';
  settings.columns = [...new Set(settings.columns)].filter((column) => COLUMNS.includes(column));
  settings.columnWidths = { ...DEFAULTS.columnWidths, ...Object.fromEntries(Object.entries(settings.columnWidths).filter(([, width]) => typeof width === 'number' && width >= 40 && width <= 2000)) };
  settings.closedSections = settings.closedSections.filter((section) => typeof section === 'string');
  settings.shortcuts = Object.fromEntries(Object.entries(settings.shortcuts).filter(([, keys]) => typeof keys === 'string'));
  return settings;
}
