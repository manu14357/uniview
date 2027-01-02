import { api } from './api';
import { BasketIcon } from './basket/icons';
import type { Entry } from './entry';
import { GroupIcon } from './groups/icons';
import { CopyIcon, ExternalIcon, FolderIcon, GridIcon, HomeIcon, ListIcon, OpenIcon, PackIcon, PanelIcon, PinIcon, RefreshIcon, RevealIcon, SearchIcon, SettingsIcon, SidebarIcon } from './icons';
import { isArchive } from './kinds';
import { NearbyIcon } from './nearby/icons';
import { sortActions } from './pane/viewMenus';
import { isRemote } from './remote/address';
import { ServerIcon } from './remote/icons';
import { keysFor, shownKeys } from './state/keys';
import type { Settings } from './state/settings';
import { TagMenuActions, type Tags } from './tags';
import { TidyIcon } from './tidy/icons';
import { canTidy } from './tidy/rules';
import type { Action, GridSize, GroupKey, Listing, View, ViewState } from './types';
import type { useWork } from './useWork';

/** What the commands work on, and what they can ask of the window. */
export interface Desk {
  isMac: boolean;
  settings: Settings;
  onSettings: (change: Partial<Settings>) => void;
  work: ReturnType<typeof useWork>;
  /** The pane that is used; `null` at Home and in the tab of a file. */
  pane: { path: string; listing: Listing | null; selected: Entry[]; view: ViewState; canBack: boolean; canForward: boolean; isPinned: boolean } | null;
  /** The folder in the other pane. */
  other: string | null;
  hasTwo: boolean;
  isFile: boolean;
  tabs: number;
  hasClosed: boolean;
  onView: (change: Partial<ViewState>) => void;
  onOpen: (entries: Entry[], where?: 'tab' | 'pane') => void;
  onRename: (path: string) => void;
  onNew: (isFolder: boolean) => void;
  tags: Tags;
  /** The saved groups of tabs. */
  groups: readonly { id: number; name: string }[];
  onGroup: (id: number) => void;
  hasBasket: boolean;
  onBasket: (entries: Entry[]) => void;
  onCopyText: (text: string) => void;
  onProblem: (cause: unknown) => void;
  /** All that only needs to be told. */
  tell: (what: Told) => void;
}
export type Told =
  | 'quick-look'
  | 'select-all'
  | 'select-none'
  | 'select-others'
  | 'select-same'
  | 'measure'
  | 'pin'
  | 'refresh'
  | 'back'
  | 'forward'
  | 'up'
  | 'home'
  | 'address'
  | 'search'
  | 'basket'
  | 'disk-use'
  | 'duplicates'
  | 'tidy'
  | 'tagged'
  | 'find-everywhere'
  | 'nearby'
  | 'receive'
  | 'add-server'
  | 'system-menu'
  | 'new-tab'
  | 'new-window'
  | 'tab-to-window'
  | 'close-tab'
  | 'reopen-tab'
  | 'duplicate-tab'
  | 'next-tab'
  | 'previous-tab'
  | 'save-group'
  | 'split'
  | 'other-pane'
  | 'swap-panes'
  | 'compare'
  | 'open-files'
  | 'palette'
  | 'settings'
  | 'full-screen';

const VIEWS: [view: View, label: string][] = [
  ['details', 'Details'],
  ['list', 'List'],
  ['grid', 'Pictures'],
  ['columns', 'Columns'],
  ['photos', 'Photos'],
];
const SIZES: GridSize[] = ['small', 'medium', 'large', 'huge'];
const GROUPS: [group: GroupKey, label: string][] = [
  ['none', 'No groups'],
  ['kind', 'Kind'],
  ['modified', 'Changed'],
  ['size', 'Size'],
  ['name', 'First letter'],
];

const isPacked = ({ name, isFolder }: Entry) => !isFolder && isArchive(name);

/** Everything that can be done right now. What makes no sense where the user is, is not there. */
export function actionsOf(desk: Desk): Action[] {
  const { isMac, settings, onSettings, work, pane, other, hasTwo, tell, onProblem } = desk;
  const list: Action[] = [];
  const add = (id: string, label: string, run: () => void, more: Omit<Partial<Action>, 'id' | 'label' | 'run'> = {}) => {
    const keys = keysFor(id, settings.shortcuts, isMac)[0];
    list.push({ id, label, run, keys: keys ? shownKeys(keys, isMac) : undefined, ...more });
  };
  const bin = isMac ? 'Trash' : 'Recycle Bin';

  if (pane) {
    const { selected, listing, view } = pane;
    const paths = selected.map(({ path }) => path);
    const none = !selected.length;
    const isFixed = !listing || listing.isArchive;
    /** On a server or phone, where only copying, moving, deleting and new names are possible. */
    const isFar = isRemote(pane.path);
    const one = selected.length === 1 ? selected[0] : null;
    add('open', 'Open', () => desk.onOpen(selected), { isOff: none, icon: <OpenIcon /> });
    add('open-tab', 'Open in a new tab', () => desk.onOpen(selected, 'tab'), { isOff: none });
    add('open-pane', 'Open in the other pane', () => desk.onOpen(selected, 'pane'), { isOff: !one?.isFolder });
    add('quick-look', 'Quick look', () => tell('quick-look'), { isOff: none });
    add('open-elsewhere', 'Open with its usual program', () => one && void api.openElsewhere(one.path).catch(onProblem), { isOff: !one, icon: <ExternalIcon /> });
    add('open-with', 'Open with…', () => one && void api.openWith(one.path).catch(onProblem), { isOff: !one || one.isFolder || isFixed || isFar });
    add('cut', 'Cut', () => work.copy(paths, true), { isOff: none || isFixed, startsGroup: true });
    add('copy', 'Copy', () => work.copy(paths, false), { isOff: none, icon: <CopyIcon /> });
    add('paste', 'Paste', () => void work.paste(pane.path), { isOff: listing?.isArchive || !work.canPaste });
    add('duplicate', 'Duplicate', () => listing && void work.run('copy', paths, listing.path, 'both'), { isOff: none || isFixed });
    add('copy-path', selected.length > 1 ? 'Copy the paths' : 'Copy the path', () => desk.onCopyText((none ? [pane.path] : paths).join('\n')));
    add('copy-name', selected.length > 1 ? 'Copy the names' : 'Copy the name', () => desk.onCopyText(selected.map(({ name }) => name).join('\n')), { isOff: none });
    add(
      'rename',
      'Rename',
      () =>
        one
          ? desk.onRename(one.path)
          : listing &&
            work.renameMany(
              selected,
              listing.entries.map(({ name }) => name),
            ),
      { isOff: none || isFixed, startsGroup: true },
    );
    add(
      'rename-many',
      'Rename many…',
      () =>
        listing &&
        work.renameMany(
          none ? listing.entries : selected,
          listing.entries.map(({ name }) => name),
        ),
      { isOff: isFixed || !listing?.entries.length },
    );
    add('trash', isFar ? 'Delete…' : `Move to the ${bin}`, () => void work.trash(paths), { isOff: none || isFixed, isDanger: true });
    add('delete', 'Delete forever…', () => void work.erase(paths), { isOff: none || isFixed, isDanger: true });
    add('new-folder', 'New folder', () => desk.onNew(true), { isOff: isFixed, startsGroup: true, icon: <FolderIcon /> });
    add('new-file', 'New text file', () => desk.onNew(false), { isOff: isFixed });
    list.push(...TagMenuActions(desk.tags, paths, desk.tags.set, () => tell('tagged')));
    add('add-to-basket', 'Put into the basket', () => desk.onBasket(selected), { isOff: none || isFixed });
    add('nearby', 'Send to a computer nearby', () => tell('nearby'), { icon: <NearbyIcon />, isOff: none || isFixed || isFar });
    add('pack', 'Pack into an archive…', () => listing && void work.pack(selected, listing), { isOff: none || isFixed || isFar, startsGroup: true, icon: <PackIcon /> });
    const canUnpack = !none && !isFar && (listing?.isArchive || selected.every(isPacked));
    add('extract-here', 'Unpack here into a folder', () => listing && void work.run('extract', paths, listing.path), { isOff: !canUnpack || isFixed });
    add('extract', 'Unpack to…', () => void api.pickFolder().then((folder) => (folder ? work.run('extract', paths, folder) : undefined), onProblem), { isOff: !canUnpack });
    add('reveal', isMac ? 'Show in Finder' : 'Show in Explorer', () => void api.reveal(none ? pane.path : paths[0]).catch(onProblem), { icon: <RevealIcon />, startsGroup: true, isOff: isFar });
    add('terminal', 'Open a terminal here', () => void api.openTerminal(one?.isFolder ? one.path : pane.path).catch(onProblem), { isOff: isFixed || isFar });
    add('share', isMac ? 'Share…' : 'Share by Windows…', () => void api.shareSheet(paths).catch(onProblem), { isOff: none || isFar || selected.some(({ isFolder }) => isFolder) });
    if (!isMac) add('system-menu', 'Menu of Windows…', () => tell('system-menu'), { isOff: isFixed || isFar });
    add('properties', 'Properties of the system', () => void api.systemProperties(one?.path ?? pane.path).catch(onProblem), { isOff: isFixed || isFar || selected.length > 1 });
    add('measure', none ? 'Count the sizes of all folders' : 'Count the size', () => tell('measure'), { isOff: isFixed || isFar || (!none && !selected.some(({ isFolder }) => isFolder)) });
    add('disk-use', 'What takes the room…', () => tell('disk-use'), { isOff: isFixed || isFar });
    add('duplicates', 'Find duplicate files…', () => tell('duplicates'), { isOff: isFixed || isFar || !selected.every(({ isFolder }) => isFolder), icon: <CopyIcon /> });
    add('tidy', 'Tidy up…', () => tell('tidy'), { isOff: isFixed || isFar || !canTidy(pane.path) || (!none && !one?.isFolder), icon: <TidyIcon /> });
    add('pin', pane.isPinned ? 'Unpin this folder' : 'Pin this folder', () => tell('pin'), { icon: <PinIcon /> });
    add('select-all', 'Select all', () => tell('select-all'), { startsGroup: true });
    add('select-none', 'Select nothing', () => tell('select-none'), { isOff: none });
    add('select-others', 'Select the others', () => tell('select-others'));
    add('select-same', 'Select the same kind', () => tell('select-same'), { isOff: none });
    add('refresh', 'Look again', () => tell('refresh'), { icon: <RefreshIcon />, startsGroup: true });
    for (const [key, label] of VIEWS) add(`view-${key}`, label, () => desk.onView({ view: key }), { isOn: view.view === key, icon: key === 'grid' ? <GridIcon /> : <ListIcon />, startsGroup: key === 'details' });
    const size = SIZES.indexOf(view.gridSize);
    const wall = view.view === 'photos' ? 'photos' : 'grid';
    add('larger', 'Larger pictures', () => desk.onView({ view: wall, gridSize: SIZES[Math.min(size + 1, 3)] }), { isOff: view.view === wall && size === 3 });
    add('smaller', 'Smaller pictures', () => desk.onView({ view: wall, gridSize: SIZES[Math.max(size - 1, 0)] }), { isOff: view.view === wall && size === 0 });
    const nothing = () => undefined;
    add('sort', 'Sort by', nothing, {
      startsGroup: true,
      more: sortActions(view, desk.onView),
    });
    add('group', 'Groups', nothing, { more: GROUPS.map(([key, label]): Action => ({ id: `group-${key}`, label, isOn: view.group === key, run: () => desk.onView({ group: key }) })) });
    add('toggle-hidden', 'Hidden files', () => onSettings({ showsHidden: !settings.showsHidden }), { isOn: settings.showsHidden, startsGroup: true });
    add('address', 'Type an address', () => tell('address'));
    add('search', 'Search', () => tell('search'), { icon: <SearchIcon /> });
    add('copy-other', 'Copy to the other pane', () => other && void work.put(paths, other, false), { isOff: none || !other, startsGroup: true });
    add('move-other', 'Move to the other pane', () => other && void work.put(paths, other, true), { isOff: none || !other || isFixed });
    add('compare', 'Compare the two panes…', () => tell('compare'), { isOff: !other });
  }
  // Home has no line for an address: the list of commands takes one.
  if (!pane) add('address', 'Type an address', () => tell('palette'));
  if (!desk.isFile) {
    add('back', 'Back', () => tell('back'), { isOff: pane ? !pane.canBack : false });
    add('forward', 'Forward', () => tell('forward'), { isOff: pane ? !pane.canForward : false });
    add('up', 'Folder above', () => tell('up'), { isOff: !pane?.listing?.parent });
    add('split', hasTwo ? 'Close the second pane' : 'Two panes', () => tell('split'), { isOn: hasTwo, startsGroup: true });
    add('other-pane', 'Go to the other pane', () => tell('other-pane'), { isOff: !hasTwo });
    add('swap-panes', 'Swap the panes', () => tell('swap-panes'), { isOff: !hasTwo });
    add('basket', 'Basket', () => tell('basket'), { isOn: desk.hasBasket, icon: <BasketIcon /> });
    add('toggle-preview', 'Preview', () => onSettings({ hasPreview: !settings.hasPreview }), { isOn: settings.hasPreview, icon: <PanelIcon /> });
    const { undo, redo } = work.history;
    add('undo', undo ? `Undo: ${undo}` : 'Undo', () => void work.undo(), { isOff: !undo, startsGroup: true });
    add('redo', redo ? `Redo: ${redo}` : 'Redo', () => void work.redo(), { isOff: !redo });
  } else {
    add('toggle-details', 'Properties of the file', () => onSettings({ hasFileProperties: !settings.hasFileProperties }), { isOn: settings.hasFileProperties });
  }
  add('home', 'Home', () => tell('home'), { icon: <HomeIcon /> });
  add('new-tab', 'New tab', () => tell('new-tab'), { startsGroup: true });
  add('new-window', 'New window', () => tell('new-window'));
  add('tab-to-window', 'Move the tab to a new window', () => tell('tab-to-window'), { isOff: desk.tabs < 2 });
  add('close-tab', 'Close the tab', () => tell('close-tab'));
  add('duplicate-tab', 'Duplicate the tab', () => tell('duplicate-tab'), { isOff: desk.isFile });
  add('reopen-tab', 'Open the closed tab again', () => tell('reopen-tab'), { isOff: !desk.hasClosed });
  add('next-tab', 'Next tab', () => tell('next-tab'), { isOff: desk.tabs < 2 });
  add('previous-tab', 'Tab before', () => tell('previous-tab'), { isOff: desk.tabs < 2 });
  add('save-group', 'Save these tabs as a group…', () => tell('save-group'), { icon: <GroupIcon />, startsGroup: true });
  if (desk.groups.length) add('open-group', 'Tab groups', () => undefined, { icon: <GroupIcon />, more: desk.groups.map(({ id, name }): Action => ({ id: `open-group-${id}`, label: name, icon: <GroupIcon />, run: () => desk.onGroup(id) })) });
  add('toggle-sidebar', 'Sidebar', () => onSettings({ hasSidebar: !settings.hasSidebar }), { isOn: settings.hasSidebar, icon: <SidebarIcon />, startsGroup: true });
  add('find-everywhere', 'Find files on this computer', () => tell('find-everywhere'), { icon: <SearchIcon /> });
  add('receive', 'Nearby', () => tell('receive'), { icon: <NearbyIcon /> });
  add('add-server', 'Add a server…', () => tell('add-server'), { icon: <ServerIcon /> });
  add('open-files', 'Open files…', () => tell('open-files'), { icon: <OpenIcon /> });
  add('palette', 'All commands', () => tell('palette'));
  add('full-screen', 'Full screen', () => tell('full-screen'));
  add('settings', 'Settings', () => tell('settings'), { icon: <SettingsIcon /> });
  return list;
}

/** All commands that there are, wherever the user is now. */
export function commandsOf(desk: Desk): Action[] {
  const none: ViewState = { view: 'grid', sort: 'name', isReversed: false, group: 'none', gridSize: 'medium' };
  const inFolder = actionsOf({ ...desk, isFile: false, pane: desk.pane ?? { path: '', listing: null, selected: [], view: none, canBack: false, canForward: false, isPinned: false } });
  const inFile = actionsOf({ ...desk, isFile: true, pane: null });
  return [...inFolder, ...inFile.filter(({ id }) => !inFolder.some((other) => other.id === id))].filter(({ more }) => !more);
}

/** The commands in the menu of a file, in order. */
export const FOR_ENTRY = [
  'open',
  'open-tab',
  'open-pane',
  'quick-look',
  'open-elsewhere',
  'open-with',
  'cut',
  'copy',
  'paste',
  'duplicate',
  'copy-path',
  'rename',
  'trash',
  'delete',
  'tags',
  'add-to-basket',
  'nearby',
  'share',
  'pack',
  'extract-here',
  'extract',
  'copy-other',
  'move-other',
  'measure',
  'duplicates',
  'tidy',
  'select-same',
  'reveal',
  'properties',
  'system-menu',
];
/** And in that of the empty space in a folder. */
export const FOR_FOLDER = ['new-folder', 'new-file', 'paste', 'undo', 'redo', 'view-details', 'view-list', 'view-grid', 'view-columns', 'view-photos', 'sort', 'group', 'toggle-hidden', 'select-all', 'refresh', 'measure', 'disk-use', 'duplicates', 'tidy', 'pin', 'terminal', 'reveal', 'copy-path', 'properties', 'system-menu'];
/** What does not apply is left out of these menus, but for the common ones, which stay in their places. */
const ALWAYS = new Set(['cut', 'copy', 'paste', 'rename', 'trash', 'new-folder']);

export const pickActions = (all: readonly Action[], ids: readonly string[]) => ids.map((id) => all.find((action) => action.id === id)).filter((action): action is Action => action !== undefined && (!action.isOff || ALWAYS.has(action.id)));
