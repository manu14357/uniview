import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ACCEPTED_EXTENSIONS } from '../../src';
import { actionsOf, commandsOf, FOR_ENTRY, FOR_FOLDER, type Desk, type Told } from './actions';
import { api, type Entry, type Place, type Start } from './api';
import { BASKET_DROP } from './basket/basket';
import { BasketPanel } from './basket/BasketPanel';
import { useBasket } from './basket/useBasket';
import { Compare } from './around/Compare';
import { Home } from './around/Home';
import { JobsPanel } from './around/JobsPanel';
import { Menu, SteadyMenu } from './around/Menu';
import { Palette } from './around/Palette';
import { nameOf } from './around/places';
import { QuickLook } from './around/QuickLook';
import { Sidebar } from './around/Sidebar';
import { TabStrip } from './around/TabStrip';
import { Details } from './Details';
import { isDraggingOut } from './drag';
import { DuplicateFiles } from './duplicates/DuplicateFiles';
import { Edge } from './Edge';
import type { Asked } from './everywhere/api';
import { ComesForward } from './everywhere/ComesForward';
import { FileView } from './FileView';
import { GroupCards, GroupList } from './groups/GroupList';
import { GroupsDialog } from './groups/GroupsDialog';
import { useGroups } from './groups/useGroups';
import { Guard } from './Guard';
import { followed, hasToBeFollowed } from './icon/follow';
import { CloseIcon } from './icons';
import { useKept } from './kept';
import { canShow, collator, isArchive } from './kinds';
import { FindEverywhere } from './find/FindEverywhere';
import { NearbyAsk, NearbyPanel, NearbyStatus } from './nearby/NearbyPanel';
import { cleaned, stepsOf } from './pane/crumbs';
import { FolderPane } from './pane/FolderPane';
import { folderOf, isOnTheWay, isSamePlace } from './paths';
import type { FolderPaneHandle } from './props';
import { isRemote, isTooFar, TOO_FAR } from './remote/address';
import { onFarDrag, type DragTold } from './remote/farDrag';
import { ServerList, serverMenu } from './remote/ServerList';
import { useRemote } from './remote/useRemote';
import { SettingsPage } from './settings/SettingsPage';
import { plural } from './state/formats';
import { addGroup, broughtBack, hasPlaces, named, openGroup, type TabGroup } from './state/groups';
import { commandFor, isTyping, keysFor, keysOf } from './state/keys';
import { arrange } from './state/order';
import { changeTabs, firstTabs, goodTabs, keptTabs, type TabChange, type Tabs } from './state/tabs';
import { useHeard } from './state/useHeard';
import { TaggedFiles, TagList, TagsContext, useTags } from './tags';
import { pauseSlow } from './thumbnails';
import { canTidy } from './tidy/rules';
import { TidyDialog } from './tidy/TidyDialog';
import type { Action, Drive, Listing, Point, ViewState } from './types';
import { UpdatePage } from './UpdatePage';
import { DiskUse } from './usage/DiskUse';
import { useSettings } from './useSettings';
import { takeReopened, useUpdate } from './useUpdate';
import { useWork, type Toast } from './useWork';

/** A viewer holds the memory of its file: those not used for longest close and open again when they are looked at. */
const MOST_VIEWERS = 4;
const MOST_RECENT = 24;
const MOST_VIEWS = 500;
const TOAST_MS = 6000;
/** Commands that also work while a name or an address is typed; the others belong to the text then. */
const WHILE_TYPING = new Set(['new-tab', 'close-tab', 'reopen-tab', 'next-tab', 'previous-tab', 'palette', 'settings', 'address', 'search', 'find-everywhere', 'refresh', 'toggle-sidebar', 'full-screen', 'open-files']);
/** The pane itself does these, where the keys go to the selected file. */
const OF_THE_PANE = new Set(['open', 'open-tab']);

interface Seen {
  selected: Entry[];
  listing: Listing | null;
}
const NOTHING_SEEN: Seen = { selected: [], listing: null };
const NO_PATHS: string[] = [];
/** The same object for the same view, so that the files need not be put in order again. */
const AS_COLUMNS = new WeakMap<ViewState, ViewState>();
function asColumns(view: ViewState): ViewState {
  if (view.view === 'columns') return view;
  if (!AS_COLUMNS.has(view)) AS_COLUMNS.set(view, { ...view, view: 'columns' });
  return AS_COLUMNS.get(view)!;
}
/** A path on its own, for what only asks for its folder. */
const asEntry = (path: string): Entry => ({ path, name: nameOf(path), isFolder: false, size: 0, modified: 0 });
const isSame = (a: string | null, b: string | null) => a?.toLowerCase() === b?.toLowerCase();

/** Tells this window of the app apart from others. */
const WINDOW = getCurrentWindow().label;
const idOf = (tab: number, pane: number) => `${WINDOW}-${tab}-${pane}`;

function openedTabs({ tab, isMain }: Start, startsWith: string, folder: string): Tabs {
  if (tab) return goodTabs(JSON.parse(tab)) ?? firstTabs(null);
  if (!isMain) return firstTabs(null);
  if (startsWith === 'folder' && folder) return firstTabs(folder);
  if (startsWith !== 'session') return firstTabs(null);
  try {
    return goodTabs(JSON.parse(localStorage.getItem('tabs') ?? 'null')) ?? firstTabs(null);
  } catch {
    return firstTabs(null);
  }
}

export function App({ start }: { start: Start }) {
  const { isMac } = start;
  const { settings, change: onSettings, theme } = useSettings();
  const [pinned, setPinned] = useKept<string[]>('pinned', []);
  const [recent, setRecent] = useKept<Entry[]>('recent', []);
  const [views, setViews] = useKept<Record<string, ViewState>>('views', {});
  const [places, setPlaces] = useState<Place[]>([]);
  const [disks, setDrives] = useState<Drive[]>([]);
  const [tabs, setTabs] = useState(() => openedTabs(start, settings.startsWith, settings.startFolder));
  const [seen, setSeen] = useState<Record<string, Seen>>({});
  const seenRef = useRef(seen);
  seenRef.current = seen;
  /** What is to be selected in a pane once it is there. */
  const [wanted, setWanted] = useState<Record<string, string[]>>({});
  const [renaming, setRenaming] = useState<string | null>(null);
  const [turn, setTurn] = useState(0);
  /** With actions of its own, or with these of the commands, which follow what is selected. */
  const [menu, setMenu] = useState<{ at: Point; actions: readonly Action[] } | { at: Point; ids: readonly string[] } | null>(null);
  const [looked, setLooked] = useState<Entry | null>(null);
  /** Two files to look at side by side. */
  const [pair, setPair] = useState<[Entry, Entry]>();
  /** The folder that the map of the disk is about, and the tag whose files are listed. */
  const [measured, setMeasured] = useState<string | null>(null);
  /** The folders in which files with the same content are looked for. */
  const [doubled, setDoubled] = useState<string[] | null>(null);
  const [shownTag, setShownTag] = useState<string | null>(null);
  /** The folder whose rules are shown. */
  const [tidied, setTidied] = useState<string | null>(null);
  /** What is to go to another computer. */
  const [sent, setSent] = useState<string[] | null>(null);
  const basket = useBasket();
  const tags = useTags();
  const groups = useGroups();
  /** A group that is to get a name: one that is there, or the tabs of this window. */
  const [naming, setNaming] = useState<TabGroup | 'new' | null>(null);
  const [front, setFront] = useState<'palette' | 'settings' | 'compare' | 'find-everywhere' | null>(null);
  /** Files are above the window, and above this folder in it. */
  const [drop, setDrop] = useState<{ target: string | null; part: string } | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const { newer, check, putOff } = useUpdate(start.isMain);
  const [isUpdating, setIsUpdating] = useState(false);
  const hasUpdatePage = newer !== null && (newer.isNeeded || isUpdating);
  /** Where the last menu of files was: the one of Windows comes there, too. */
  const menuAt = useRef<Point>({ x: 320, y: 200 });
  const handles = useRef(new Map<string, FolderPaneHandle>());
  const revealLabel = isMac ? 'Show in Finder' : 'Show in Explorer';

  const tabsRef = useRef(tabs);
  const change = useCallback((next: TabChange) => {
    tabsRef.current = changeTabs(tabsRef.current, next); // several can come at once
    setTabs(tabsRef.current);
  }, []);
  /** Files in tabs that were not looked at since they came from a group, which knows only their places. */
  const unseen = useRef(new Set(tabs.all.flatMap((one) => (one.kind === 'file' && !one.others.length ? [one.id] : []))));
  const putTabs = useCallback((next: Tabs) => {
    for (const one of next.all) if (one.kind === 'file' && !one.others.length) unseen.current.add(one.id);
    tabsRef.current = next;
    setTabs(next);
  }, []);
  const tab = tabs.all.find(({ id }) => id === tabs.active) ?? tabs.all[0];
  const folderTab = tab.kind === 'folder' ? tab : null;
  const paneId = folderTab ? idOf(folderTab.id, folderTab.active) : '';
  const path = folderTab ? folderTab.panes[folderTab.active].path : null;
  const other = folderTab && folderTab.panes.length > 1 ? folderTab.panes[1 - folderTab.active].path : null;
  // Right after another folder was chosen, this is still of the one before: nothing may be done with that.
  const last = seen[paneId] ?? NOTHING_SEEN;
  const { selected, listing } = last.listing && !isSamePlace(last.listing.path, path) ? NOTHING_SEEN : last;

  const say = useCallback((cause: unknown) => setToast({ text: cause instanceof Error ? cause.message : String(cause) }), []);
  const onMade = useCallback((folder: string, paths: string[]) => {
    const all = tabsRef.current.all.flatMap((one) => (one.kind === 'folder' ? one.panes.map((pane, i) => ({ id: idOf(one.id, i), path: pane.path })) : []));
    const there = all.filter((pane) => isSame(pane.path, folder));
    if (there.length) setWanted((now) => ({ ...now, ...Object.fromEntries(there.map(({ id }) => [id, paths])) }));
    setTurn((n) => n + 1);
  }, []);
  const onChanged = useCallback(() => setTurn((n) => n + 1), []);
  const work = useWork({ settings, onSettings, isMac, onToast: setToast, onProblem: say, onMade, onNew: setRenaming, onChanged });

  // Tags and the basket go along with the files.
  useHeard<[from: string, to: string][]>('moved', (moves) => {
    for (const [from, to] of moves) {
      tags.moved(from, to);
      basket.moved(from, to);
    }
  });

  // Rules can give tags, and undo takes them again.
  useHeard<[path: string, tag: string, isOn: boolean][]>('tagged', (given) => {
    const groups = new Map<string, string[]>();
    for (const [path, tag, isOn] of given) {
      const key = `${isOn ? '+' : '-'}${tag}`;
      const known = groups.get(key);
      if (known) known.push(path);
      else groups.set(key, [path]);
    }
    groups.forEach((paths, key) => tags.set(paths, key.slice(1), key.startsWith('+')));
  });

  // ── Places ─────────────────────────────────────────────────────────────────
  const lookForDrives = useCallback(() => void api.drives().then(setDrives, () => undefined), []);
  useEffect(() => {
    api.places().then(setPlaces, () => undefined);
    lookForDrives();
    window.addEventListener('focus', lookForDrives);
    return () => window.removeEventListener('focus', lookForDrives);
  }, [lookForDrives]);
  // The free space is another one after files were copied or deleted.
  useEffect(lookForDrives, [work.history, lookForDrives]);
  const isNetwork = useCallback((folder: string) => isRemote(folder) || folder.startsWith('\\\\') || disks.some((drive) => drive.kind === 'network' && folder.toLowerCase().startsWith(drive.path.toLowerCase())), [disks]);

  // ── The window ─────────────────────────────────────────────────────────────
  useEffect(() => {
    if (start.isMain) localStorage.setItem('tabs', JSON.stringify(keptTabs(tabs)));
  }, [tabs, start.isMain]);
  const title = tab.kind === 'file' ? tab.entry.name : path && nameOf(path);
  useEffect(() => {
    getCurrentWindow()
      .setTitle(title ? `${title} – UniView` : 'UniView')
      .catch(() => undefined);
  }, [title]);
  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(timer);
  }, [toast]);
  // In the middle of the work it only says so.
  useEffect(() => {
    if (newer && !newer.isNeeded) setToast({ text: `UniView ${newer.version} is here.`, action: ['Update', () => setIsUpdating(true)] });
  }, [newer]);
  useEffect(() => pauseSlow(tab.kind === 'file'), [tab.kind]);
  const lookForUpdate = async () => {
    const isNewer = await check();
    setIsUpdating(isNewer);
    if (isNewer) setFront(null);
    return isNewer;
  };

  // ── Files ──────────────────────────────────────────────────────────────────
  const reveal = useCallback((entry: Entry) => void api.reveal(entry.path).catch(say), [say]);
  const openElsewhere = useCallback((entry: Entry) => void api.openElsewhere(entry.path).catch(say), [say]);
  const { look, ask } = work;
  const copyText = useCallback(
    (text: string) =>
      void navigator.clipboard.writeText(text).then(
        () => {
          setToast({ text: `Copied: ${text.length > 90 ? `${text.slice(0, 90)}…` : text}` });
          void look();
        },
        () => say('It could not be copied.'),
      ),
    [look, say],
  );
  const copyPath = useCallback((entry: Entry) => copyText(entry.path), [copyText]);
  const remember = useCallback((entry: Entry) => setRecent((now) => [entry, ...now.filter((one) => one.path !== entry.path)].slice(0, MOST_RECENT)), [setRecent]);

  const openFile = useCallback(
    (entry: Entry, others: Entry[] = []) => {
      if (isTooFar(entry)) return say(TOO_FAR);
      change({ do: 'open-file', entry, others });
      remember(entry);
    },
    [change, remember, say],
  );
  const usualView = useMemo<ViewState>(() => ({ view: settings.view, sort: settings.sort, isReversed: settings.isReversed, then: { sort: settings.thenSort, isReversed: settings.isThenReversed }, group: settings.group, gridSize: settings.gridSize }), [settings.view, settings.sort, settings.isReversed, settings.thenSort, settings.isThenReversed, settings.group, settings.gridSize]);
  /** Folders that were come to through columns, which stay then. How they are shown otherwise is not changed by that. */
  const [inColumns, setInColumns] = useState<readonly string[]>(NO_PATHS);
  const viewOfRef = useRef<(folder: string) => ViewState>(() => usualView);
  const go = useCallback(
    (to: string | null, where?: 'tab' | 'pane') => {
      if (where === 'pane') {
        const now = tabsRef.current.all.find(({ id }) => id === tabsRef.current.active);
        if (now?.kind !== 'folder') return;
        if (now.panes.length < 2) return change({ do: 'split', path: to });
        return change({ do: 'go', path: to, pane: 1 - now.active });
      }
      if (where !== 'tab') {
        const now = tabsRef.current.all.find(({ id }) => id === tabsRef.current.active);
        // The tab of a file stays as it is.
        if (now?.kind === 'folder') {
          const from = now.panes[now.active].path;
          const stays = from !== null && to !== null && isOnTheWay(from, to) && viewOfRef.current(from).view === 'columns';
          if (to !== null) setInColumns((all) => (all.includes(to) === stays ? all : stays ? [...all, to] : all.filter((one) => one !== to)));
          return change({ do: 'go', path: to });
        }
      }
      const known = settings.reusesTabs && tabsRef.current.all.find((one) => one.kind === 'folder' && isSame(one.panes[one.active].path, to));
      if (known) change({ do: 'show', id: known.id });
      else change({ do: 'open-folder', path: to });
    },
    [change, settings.reusesTabs],
  );
  const openFound = useCallback(
    (entries: Entry[], siblings: Entry[] = [], where?: 'tab' | 'pane') => {
      const folders = entries.filter(({ isFolder, name }) => isFolder || isArchive(name));
      const files = entries.filter((entry) => !folders.includes(entry));
      folders.forEach((folder, i) => go(folder.path, folders.length > 1 && i > 0 ? 'tab' : where));
      const shown = files.filter(({ name }) => settings.opensInViewer && canShow(name));
      const others = siblings.filter(({ isFolder, name }) => !isFolder && canShow(name));
      for (const file of shown) openFile(file, others);
      const rest = files.filter((file) => !shown.includes(file));
      // Many programs at once are seldom meant.
      if (rest.length > 8) setToast({ text: `${rest.length} files would open in other programs at once. Select fewer of them.` });
      else rest.forEach(openElsewhere);
    },
    [go, openFile, openElsewhere, settings.opensInViewer],
  );
  /** A shortcut to a folder or to a file that UniView shows leads there, and is not started. What is opened beside is looked into, also a program of a Mac. */
  const open = useCallback(
    (entries: Entry[], siblings?: Entry[], where?: 'tab' | 'pane') => {
      if (hasToBeFollowed(entries, isMac && !where)) void followed(entries, settings.opensInViewer, isMac && !where).then((found) => openFound(found, [], where));
      else openFound(entries, siblings, where);
    },
    [isMac, openFound, settings.opensInViewer],
  );
  /** Files from outside of this window: each gets a tab, and a single one knows the others in its folder. */
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  /** The other files in the folder of one in a tab, for the way to the next. */
  const findOthers = useCallback(
    (entry: Entry) => {
      api
        .listFolder(folderOf(entry))
        .then(({ entries: all }) => {
          const { view, sort, isReversed, group, gridSize } = settingsRef.current;
          const others = arrange(all, { view, sort, isReversed, group, gridSize }, settingsRef.current)
            .flatMap((section) => section.entries)
            .filter(({ isFolder, name }) => !isFolder && canShow(name));
          const own = tabsRef.current.all.find((one) => one.kind === 'file' && one.entry.path === entry.path);
          if (own) change({ do: 'file', id: own.id, entry, others });
        })
        .catch(() => undefined); // it is only for the way to the next file
    },
    [change],
  );
  useEffect(() => {
    if (tab.kind !== 'file' || !unseen.current.delete(tab.id)) return;
    const { id, entry: known } = tab;
    void api.fileEntry(known.path).then(
      (entry) => {
        // It may have been changed since.
        if (entry.modified !== known.modified || entry.size !== known.size) change({ do: 'file', id, entry });
        findOthers(entry);
      },
      () => undefined, // the viewer says that it is gone
    );
  }, [tab.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const openAllFound = useCallback(
    (entries: Entry[]) => {
      const folders = entries.filter(({ isFolder, name }) => isFolder || isArchive(name));
      const files = entries.filter((entry) => !folders.includes(entry));
      folders.forEach(({ path: folder }, i) => go(folder, i > 0 ? 'tab' : undefined));
      for (const entry of files) {
        if (canShow(entry.name)) openFile(entry, files.length > 1 ? files : []);
        else setToast({ text: `UniView cannot show “${entry.name}”.`, action: ['Open with its usual program', () => openElsewhere(entry)] });
      }
      if (files.length === 1 && canShow(files[0].name)) findOthers(files[0]);
    },
    [findOthers, go, openFile, openElsewhere],
  );
  const openAll = useCallback(
    (entries: Entry[]) => {
      if (hasToBeFollowed(entries, false)) void followed(entries, true, false).then(openAllFound);
      else openAllFound(entries);
    },
    [openAllFound],
  );
  const remote = useRemote({ isMac, onGo: go, onChanged, onProblem: say });
  const { phones, wants } = remote;
  const drives = useMemo(() => [...disks, ...phones], [disks, phones]);
  /** A typed path can be of a folder or of a file. */
  const goTo = useCallback(
    (to: string, where?: 'tab') => {
      if (wants(to)) return;
      const now = tabsRef.current.all.find(({ id }) => id === tabsRef.current.active);
      const here = now?.kind === 'folder' ? now.panes[now.active].path : null;
      // The folders above and those that are listed are known to be folders: a slow drive is not asked once more.
      if (where || here?.toLowerCase().startsWith(to.toLowerCase()) || Object.values(seenRef.current).some(({ listing: one }) => one?.entries.some((entry) => entry.isFolder && entry.path === to))) return go(to, where);
      void api.fileEntry(to).then((entry) => openAll([entry]), say);
    },
    [go, openAll, say, wants],
  );
  /** What is typed for the address is a place, or else a program that starts in the folder. */
  const goToText = useCallback(
    (text: string, folder: string) => {
      if (wants(cleaned(text))) return;
      const above = stepsOf(folder, start.separator).find((step) => isSamePlace(step.path, cleaned(text)));
      if (above) return go(above.path);
      const run = async () => {
        const found = await api.lookUp(folder, text, settings.startsPrograms);
        if (found.kind === 'place') return openAll([found.entry]);
        if (settings.asksBeforePrograms) {
          const place = nameOf(folder);
          const { isConfirmed, isTicked } = await ask({ title: `Start “${found.name}” in this folder?`, text: `This is not a folder or file to open, so the program of this name starts in “${place}”, as if you had typed it in a terminal.`, names: [text.trim()], confirm: 'Start', option: 'Do not ask again' });
          if (!isConfirmed) return;
          if (isTicked) onSettings({ asksBeforePrograms: false });
        }
        const note = await api.runIn(folder, text);
        if (note) setToast({ text: note });
      };
      run().catch(say);
    },
    [ask, go, onSettings, openAll, say, settings.asksBeforePrograms, settings.startsPrograms, start.separator, wants],
  );
  const pickFiles = useCallback(() => void api.pickFiles(ACCEPTED_EXTENSIONS.map((extension) => extension.slice(1))).then(openAll, say), [openAll, say]);
  const pickFolder = useCallback(() => void api.pickFolder().then((folder) => folder && go(folder), say), [go, say]);
  const togglePin = useCallback((folder: string) => setPinned((now) => (now.includes(folder) ? now.filter((one) => one !== folder) : [...now, folder].sort(collator.compare))), [setPinned]);
  const stepFile = useCallback(
    (entry: Entry) => {
      const { all, active } = tabsRef.current;
      if (all.some((one) => one.kind === 'file' && one.entry.path === entry.path)) change({ do: 'open-file', entry, others: [] });
      else change({ do: 'file', id: active, entry });
      remember(entry);
    },
    [change, remember],
  );

  // ── How folders are shown ──────────────────────────────────────────────────
  const viewOf = (folder: string) => {
    const own = (settings.remembersViews && views[folder]) || usualView;
    return inColumns.includes(folder) ? asColumns(own) : own;
  };
  viewOfRef.current = viewOf;
  const changeView = useCallback(
    (folder: string, next: Partial<ViewState>) => {
      if (next.view) setInColumns((all) => (all.includes(folder) ? all.filter((one) => one !== folder) : all));
      if (!settings.remembersViews) {
        const { then, ...rest } = next;
        return onSettings('then' in next ? { ...rest, thenSort: then?.sort ?? 'name', isThenReversed: then?.isReversed ?? false } : rest);
      }
      setViews((now) => {
        const { [folder]: own, ...rest } = now;
        // The ones used last come last, and the first ones go.
        return Object.fromEntries([...Object.entries(rest).slice(1 - MOST_VIEWS), [folder, { ...usualView, ...own, ...next }]]);
      });
    },
    [settings.remembersViews, onSettings, setViews, usualView],
  );
  const quietSettings = useMemo(() => ({ ...settings, hasThumbnails: false }), [settings]);
  const settingsFor = (folder: string) => (settings.hasThumbnails && (isRemote(folder) || (!settings.networkThumbnails && isNetwork(folder))) ? quietSettings : settings);

  // ── What the system and other programs hand over ──────────────────────────
  const showAsked = useRef<(asked: Asked) => void>(() => undefined);
  const dropped = useRef<(paths: string[], at: Point, target: string | null) => void>(() => undefined);
  dropped.current = (paths, at, target) => {
    const openThem = () => void Promise.all(paths.map((one) => api.fileEntry(one).catch(() => null))).then((entries) => openAll(entries.filter((entry) => entry !== null)));
    if (target === BASKET_DROP) return void Promise.all(paths.map((one) => api.fileEntry(one).catch(() => null))).then((entries) => putIntoBasket(entries.filter((entry) => entry !== null)));
    if (!target) return isDraggingOut() ? undefined : openThem();
    // Let go where they are already.
    if (isDraggingOut() && paths.every((one) => isSame(folderOf(asEntry(one)), target) || isSame(one, target))) return;
    const name = nameOf(target);
    setMenu({
      at,
      actions: [
        { id: 'drop-copy', label: `Copy to “${name}”`, run: () => void work.put(paths, target, false) },
        { id: 'drop-move', label: `Move to “${name}”`, run: () => void work.put(paths, target, true) },
        ...(isDraggingOut() ? [] : [{ id: 'drop-open', label: 'Open in UniView', startsGroup: true, run: openThem }]),
        { id: 'drop-none', label: 'Cancel', startsGroup: true, run: () => undefined },
      ],
    });
  };
  useEffect(() => {
    openAll(start.files);
    if (start.isMain) void Promise.all(takeReopened().map((before) => api.fileEntry(before).catch(() => null))).then((entries) => entries.forEach((entry) => entry && openAll([entry])));
    const dragged = (told: DragTold) => {
      if (told.type === 'leave') return setDrop(null);
      const { at } = told;
      const element = document.elementFromPoint(at.x, at.y);
      const target = element?.closest<HTMLElement>('[data-drop]')?.dataset.drop ?? null;
      // A folder can be there more than once, in the sidebar and as a tab: only the one below the pointer is marked.
      const part = element?.closest<HTMLElement>('[data-part]')?.dataset.part ?? '';
      if (told.type === 'over') return setDrop((now) => (now && now.target === target && now.part === part ? now : { target, part }));
      setDrop(null);
      dropped.current(told.paths, at, target);
    };
    const endFar = onFarDrag(dragged);
    // Only what is meant for this window.
    const here = getCurrentWebview();
    const stops = [
      here.listen<Entry[]>('open-files', ({ payload }) => openAll(payload)),
      here.listen<Asked>('show-here', ({ payload }) => showAsked.current(payload)),
      here.listen<string | null>('exported', ({ payload }) => {
        if (!payload) setToast({ text: 'The file could not be saved.' });
        else setToast({ text: `Saved in your downloads as “${payload.split(/[\\/]/).pop()}”.`, action: [revealLabel, () => void api.reveal(payload).catch(say)] });
      }),
      here.onDragDropEvent(({ payload }) => {
        if (payload.type === 'leave') return dragged({ type: 'leave' });
        const at = { x: payload.position.x / devicePixelRatio, y: payload.position.y / devicePixelRatio };
        dragged(payload.type === 'drop' ? { type: 'drop', paths: payload.paths, at } : { type: 'over', paths: [], at });
      }),
    ];
    return () => {
      endFar();
      stops.forEach((stop) => void stop.then((end) => end()));
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // ── Commands ───────────────────────────────────────────────────────────────
  const newTab = () => {
    const to = settings.newTab === 'same' ? path : settings.newTab === 'folder' ? settings.newTabFolder || null : null;
    change({ do: 'open-folder', path: to });
  };
  const putIntoBasket = (entries: Entry[]) => {
    const count = basket.add(entries);
    onSettings({ hasBasket: true });
    // The basket shows itself what came into it.
    if (!count) setToast({ text: 'All of it is in the basket already.' });
  };
  const makeNew = (isFolder: boolean) => {
    if (!listing) return;
    void work.make(listing, isFolder).then((made) => {
      if (!made) return;
      onMade(listing.path, [made]);
      setRenaming(made);
    });
  };
  const toWindow = (id: number) => {
    const moved = tabsRef.current.all.find((one) => one.id === id);
    // A window without a tab would only be empty.
    if (!moved || tabsRef.current.all.length < 2) return;
    const handed = keptTabs({ all: [moved], active: id, used: [id], closed: [], nextId: id + 1 });
    void api.newWindow(JSON.stringify(handed)).then(() => change({ do: 'close', id }), say);
  };
  /** A group in place of the tabs, which can be brought back. */
  const showGroup = (group: TabGroup) => {
    const before = tabsRef.current;
    putTabs(openGroup(before, group));
    if (hasPlaces(before)) setToast({ text: `“${group.name}” is open in place of ${plural(before.all.length, 'tab')}.`, action: ['Undo', () => putTabs(broughtBack(tabsRef.current, before))] });
  };
  const toNewWindow = (group: TabGroup) => void api.newWindow(JSON.stringify(group.tabs)).catch(say);
  const nameGroup = (name: string | null) => {
    setNaming(null);
    if (!name) return;
    if (naming !== 'new') return naming ? groups.rename(naming.id, name) : undefined;
    const same = named(groups.groups, name);
    groups.save(name, tabsRef.current);
    setToast({ text: `${plural(tabsRef.current.all.length, 'tab')} saved as “${same?.name ?? name}”.`, action: same && ['Undo', () => groups.replace(same.id, same.tabs)] });
  };
  useEffect(() => {
    if (groups.isFull) say('There is no more room to keep groups of tabs. Delete some that you do not need.');
  }, [groups.isFull, say]);
  const told = (what: Told) => {
    const handle = handles.current.get(paneId);
    switch (what) {
      case 'quick-look': {
        if (selected.some(isTooFar)) return say(TOO_FAR);
        setPair(selected.length === 2 && selected.every(({ isFolder }) => !isFolder) ? [selected[0], selected[1]] : undefined);
        return setLooked(selected[0] ?? null);
      }
      case 'nearby':
        return setSent(selected.map((entry) => entry.path));
      case 'receive':
        return setSent([]);
      case 'system-menu': {
        const { x, y } = menuAt.current;
        const isBackground = !selected.length;
        return void api.systemMenu(isBackground ? [path!] : selected.map((entry) => entry.path), x, y, isBackground).then((chosen) => {
          // These two are done by UniView, so that they can be undone.
          if (chosen === 'rename' && selected.length === 1) setRenaming(selected[0].path);
          else if (chosen === 'delete') void work.trash(selected.map((entry) => entry.path));
          else onChanged();
        }, say);
      }
      case 'basket':
        return onSettings({ hasBasket: !settings.hasBasket });
      case 'disk-use':
        return setMeasured((selected.length === 1 && selected[0].isFolder ? selected[0].path : path) ?? null);
      case 'duplicates':
        return setDoubled(selected.length ? selected.map((entry) => entry.path) : path ? [path] : null);
      case 'tidy':
        return setTidied((selected.length === 1 && selected[0].isFolder ? selected[0].path : path) ?? null);
      case 'tagged':
        return setShownTag(tags.tags.find(({ id }) => tags.all(id).length)?.id ?? tags.tags[0].id);
      case 'select-all':
        return handle?.select('all');
      case 'select-none':
        return handle?.select('none');
      case 'select-others':
        return handle?.select('others');
      case 'select-same':
        return handle?.select('same-kind');
      case 'measure':
        return handle?.measure();
      case 'address':
        return handle?.typeAddress();
      case 'search':
        return handle?.search();
      case 'pin':
        return path ? togglePin(path) : undefined;
      case 'add-server':
        return remote.add();
      case 'refresh':
        remote.again();
        return setTurn((n) => n + 1);
      case 'back':
        return change({ do: 'back' });
      case 'forward':
        return change({ do: 'forward' });
      case 'up': {
        if (!listing?.parent) return;
        // The folder that one comes from is the one to look at next.
        setWanted((now) => ({ ...now, [paneId]: [listing.path] }));
        return go(listing.parent);
      }
      case 'home':
        return go(null);
      case 'new-tab':
        return newTab();
      case 'new-window':
        return void api.newWindow(null).catch(say);
      case 'tab-to-window':
        return toWindow(tab.id);
      case 'save-group':
        return setNaming('new');
      case 'close-tab':
        return change({ do: 'close', id: tab.id });
      case 'reopen-tab':
        return change({ do: 'reopen' });
      case 'duplicate-tab':
        return change({ do: 'duplicate', id: tab.id });
      case 'next-tab':
        return change({ do: 'step', by: 1 });
      case 'previous-tab':
        return change({ do: 'step', by: -1 });
      case 'split':
        return change(folderTab && folderTab.panes.length > 1 ? { do: 'unsplit' } : { do: 'split' });
      case 'other-pane': {
        if (!folderTab) return;
        change({ do: 'pane', at: 1 - folderTab.active });
        return handles.current.get(idOf(folderTab.id, 1 - folderTab.active))?.focus();
      }
      case 'swap-panes':
        return change({ do: 'swap' });
      case 'open-files':
        return pickFiles();
      case 'find-everywhere':
      case 'compare':
      case 'palette':
      case 'settings':
        return setFront(what);
      case 'full-screen': {
        const own = getCurrentWindow();
        return void own
          .isFullscreen()
          .then((isFull) => own.setFullscreen(!isFull))
          .catch(() => undefined);
      }
    }
  };
  const desk: Desk = {
    isMac,
    settings,
    onSettings,
    work,
    pane: folderTab && path !== null ? { path, listing, selected, view: viewOf(path), canBack: folderTab.panes[folderTab.active].back.length > 0, canForward: folderTab.panes[folderTab.active].forward.length > 0, isPinned: pinned.includes(path) } : null,
    other,
    hasTwo: (folderTab?.panes.length ?? 0) > 1,
    isFile: !folderTab,
    tabs: tabs.all.length,
    hasClosed: tabs.closed.length > 0,
    onView: (next) => path !== null && changeView(path, next),
    onOpen: (entries, where) => open(entries, listing?.entries, where),
    onRename: setRenaming,
    onNew: makeNew,
    tags,
    groups: groups.groups,
    onGroup: (id) => {
      const group = groups.groups.find((one) => one.id === id);
      if (group) showGroup(group);
    },
    hasBasket: settings.hasBasket,
    onBasket: putIntoBasket,
    onCopyText: copyText,
    onProblem: say,
    tell: told,
  };
  const actions = actionsOf(desk);

  // Panes and dialogs have menus and windows of their own.
  const isCovered = () => document.querySelector('dialog[open], .menu-level') !== null || sent !== null || hasUpdatePage || measured !== null || remote.dialog !== null || doubled !== null || shownTag !== null || tidied !== null || front !== null || looked !== null || menu !== null || work.dialog !== null;
  const onKey = (event: KeyboardEvent) => {
    if (isCovered() || event.defaultPrevented) return;
    if (tab.kind === 'file' && event.ctrlKey && (event.key === 'PageUp' || event.key === 'PageDown')) {
      const next = tab.others[tab.others.findIndex((one) => one.path === tab.entry.path) + (event.key === 'PageUp' ? -1 : 1)];
      if (next) stepFile(next);
      return event.preventDefault();
    }
    const keys = keysOf(event, isMac);
    const number = /^Ctrl\+([1-9])$/.exec(keys)?.[1];
    if (number) {
      const wantedTab = number === '9' ? tabs.all[tabs.all.length - 1] : tabs.all[Number(number) - 1];
      if (wantedTab) change({ do: 'show', id: wantedTab.id });
      return event.preventDefault();
    }
    const id = commandFor(keys, settings.shortcuts, isMac);
    const action = id === null || OF_THE_PANE.has(id) ? undefined : actions.find((one) => one.id === id);
    if (!action || (isTyping(event.target) && !WHILE_TYPING.has(action.id))) return;
    // Text that is looked at is copied, and the list of the basket has keys of its own.
    if (event.target instanceof Element && event.target.closest('[data-own-keys]') && !WHILE_TYPING.has(action.id)) return;
    // A button in use has the space bar for itself.
    if (!/\+|^F\d/.test(keys) && event.target instanceof Element && event.target.closest('button, a, select, [role="menuitem"], [role="separator"]')) return;
    event.preventDefault();
    // The clipboard can change without a word: pasting looks at it anew.
    if (!action.isOff || (action.id === 'paste' && !listing?.isArchive)) action.run();
  };
  /** A key can come right after a click, before this window heard what was clicked. */
  const catchUp = () => {
    const own = handles.current.get(paneId)?.seen();
    if (own && (own.selected !== last.selected || own.listing !== last.listing)) flushSync(() => setSeen((now) => ({ ...now, [paneId]: own })));
  };
  const catchUpRef = useRef(catchUp);
  catchUpRef.current = catchUp;
  const onKeyRef = useRef(onKey);
  onKeyRef.current = onKey;
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      catchUpRef.current();
      onKeyRef.current(event);
    };
    window.addEventListener('keydown', listener, true);
    return () => window.removeEventListener('keydown', listener, true);
  }, []);
  // The buttons at the side of a mouse.
  useEffect(() => {
    const onButton = (event: MouseEvent) => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      change({ do: event.button === 3 ? 'back' : 'forward' });
    };
    window.addEventListener('mouseup', onButton);
    return () => window.removeEventListener('mouseup', onButton);
  }, [change]);

  // ── Menus ──────────────────────────────────────────────────────────────────
  const placeMenu = (at: Point, folder: string) =>
    setMenu({
      at,
      actions: [
        { id: 'open', label: 'Open', run: () => go(folder) },
        { id: 'open-tab', label: 'Open in a new tab', run: () => go(folder, 'tab') },
        ...(folderTab ? [{ id: 'open-pane', label: 'Open in the other pane', run: () => go(folder, 'pane') }] : []),
        { id: 'pin', label: pinned.includes(folder) ? 'Unpin' : 'Pin', startsGroup: true, run: () => togglePin(folder) },
        { id: 'copy-path', label: 'Copy the path', run: () => copyText(folder) },
        ...(canTidy(folder) ? [{ id: 'tidy', label: 'Tidy up…', run: () => setTidied(folder) }] : []),
        ...(isRemote(folder)
          ? []
          : [
              { id: 'terminal', label: 'Open a terminal here', run: () => void api.openTerminal(folder).catch(say) },
              { id: 'reveal', label: revealLabel, run: () => void api.reveal(folder).catch(say) },
            ]),
      ],
    });
  const entryMenu = (at: Point, entry: Entry | null) => {
    if (!entry) return;
    if (entry.isFolder) return placeMenu(at, entry.path);
    setMenu({
      at,
      actions: [
        { id: 'open', label: 'Open', run: () => goTo(entry.path) },
        { id: 'folder', label: 'Open its folder', run: () => go(folderOf(entry)) },
        { id: 'open-elsewhere', label: 'Open with its usual program', run: () => openElsewhere(entry) },
        { id: 'copy-path', label: 'Copy the path', startsGroup: true, run: () => copyPath(entry) },
        ...(isRemote(entry.path) ? [] : [{ id: 'reveal', label: revealLabel, run: () => reveal(entry) }]),
        { id: 'forget', label: 'Take out of this list', startsGroup: true, run: () => setRecent((now) => now.filter((one) => one.path !== entry.path)) },
      ],
    });
  };
  const groupMenu = (at: Point, group: TabGroup) =>
    setMenu({
      at,
      actions: [
        { id: 'open', label: 'Open in place of these tabs', run: () => showGroup(group) },
        { id: 'add', label: 'Add to these tabs', run: () => putTabs(addGroup(tabsRef.current, group)) },
        { id: 'window', label: 'Open in a new window', run: () => toNewWindow(group) },
        {
          id: 'save',
          label: 'Save these tabs in it',
          startsGroup: true,
          run: () => {
            groups.replace(group.id, tabsRef.current);
            setToast({ text: `“${group.name}” has these tabs now.`, action: ['Undo', () => groups.replace(group.id, group.tabs)] });
          },
        },
        { id: 'rename', label: 'Rename…', run: () => setNaming(group) },
        {
          id: 'delete',
          label: 'Delete the group',
          startsGroup: true,
          isDanger: true,
          run: () => {
            const place = groups.groups.findIndex((one) => one.id === group.id);
            groups.remove(group.id);
            setToast({ text: `The group “${group.name}” is deleted. Its files and folders are not touched.`, action: ['Undo', () => groups.bringBack(group, place)] });
          },
        },
      ],
    });
  const tabMenu = (at: Point, id: number) => {
    const one = tabs.all.find((each) => each.id === id);
    if (!one) return;
    const place = one.kind === 'file' ? one.entry.path : one.panes[one.active].path;
    setMenu({
      at,
      actions: [
        { id: 'new-tab', label: 'New tab', run: newTab },
        { id: 'duplicate-tab', label: 'Duplicate', isOff: one.kind === 'file', run: () => change({ do: 'duplicate', id }) },
        { id: 'pin-tab', label: one.isPinned ? 'Unpin the tab' : 'Pin the tab', run: () => change({ do: 'pin', id }) },
        { id: 'save-group', label: 'Save all tabs as a group…', run: () => setNaming('new') },
        { id: 'window', label: 'Move to a new window', isOff: tabs.all.length < 2, run: () => toWindow(id) },
        { id: 'copy-path', label: 'Copy the path', isOff: !place, run: () => place && copyText(place) },
        { id: 'close', label: 'Close', startsGroup: true, run: () => change({ do: 'close', id }) },
        { id: 'close-others', label: 'Close the others', isOff: tabs.all.length < 2, run: () => change({ do: 'close-others', id }) },
        { id: 'close-right', label: 'Close those on the right', isOff: tabs.all[tabs.all.length - 1].id === id, run: () => change({ do: 'close-right', id }) },
        { id: 'reopen', label: 'Open the closed tab again', isOff: !tabs.closed.length, run: () => change({ do: 'reopen' }) },
      ],
    });
  };

  // ── What is in the window ──────────────────────────────────────────────────
  const live = useMemo(() => new Set(tabs.used.filter((id) => tabs.all.some((one) => one.id === id && one.kind === 'file')).slice(0, MOST_VIEWERS)), [tabs]);
  const siblings = useMemo(() => (looked && listing && path ? arrange(listing.entries, viewOf(path), settings).flatMap((section) => section.entries) : []), [looked !== null, listing, path]); // eslint-disable-line react-hooks/exhaustive-deps
  const startedWidth = useRef(0);
  const panesRef = useRef<HTMLDivElement>(null);
  const isHome = tab.kind === 'folder' && path === null;
  const otherListing = folderTab ? (seen[idOf(folderTab.id, 1 - folderTab.active)]?.listing ?? null) : null;
  const dropIn = (part: string) => (drop?.part === part ? drop.target : null);
  const select = (id: string, paths: string[]) => setWanted((now) => ({ ...now, [id]: paths }));
  /** Goes to a folder, with something in it selected. */
  const showIn = (folder: string, chosen?: string) => {
    go(folder);
    const now = tabsRef.current.all.find(({ id }) => id === tabsRef.current.active);
    if (chosen && now?.kind === 'folder') select(idOf(now.id, now.active), [chosen]);
  };
  showAsked.current = (asked) => {
    if (asked.what === 'settings') return setFront('settings');
    setFront(null);
    showIn(folderOf(asEntry(asked.path)), asked.path);
  };

  return (
    <TagsContext.Provider value={tags}>
      <div className="app">
        <TabStrip
          tabs={tabs.all}
          active={tab.id}
          isMac={isMac}
          hasSidebar={settings.hasSidebar}
          closesByMiddleClick={settings.closesTabsByMiddleClick}
          dropTarget={dropIn('tabs')}
          onSidebar={() => onSettings({ hasSidebar: !settings.hasSidebar })}
          onShow={(id) => change({ do: 'show', id })}
          onClose={(id) => change({ do: 'close', id })}
          onNew={newTab}
          onMove={(id, to) => change({ do: 'move', id, to })}
          onMenu={tabMenu}
          onOut={toWindow}
          more={<NearbyStatus onOpen={() => setSent([])} />}
          onProblem={say}
        />
        <div className="app-main">
          {settings.hasSidebar && (
            <Sidebar
              places={places}
              drives={drives}
              pinned={pinned}
              recent={recent}
              path={path}
              isHome={isHome}
              settings={settings}
              onSettings={onSettings}
              dropTarget={dropIn('sidebar')}
              onHome={() => go(null)}
              onGo={go}
              onPinned={setPinned}
              onRecent={(entry) => goTo(entry.path)}
              onOpenFiles={pickFiles}
              onShowSettings={() => setFront('settings')}
              onMenu={placeMenu}
              servers={{
                list: (
                  <ServerList
                    servers={remote.servers}
                    path={path}
                    dropTarget={dropIn('sidebar')}
                    onGo={(to, where) => {
                      remote.again();
                      go(to, where);
                    }}
                    onMenu={(at, server) => setMenu({ at, actions: serverMenu(server, { onGo: go, onChange: () => remote.change(server), onRemove: () => remote.remove(server), onCopyText: copyText }) })}
                    onAdd={() => remote.add()}
                  />
                ),
                onAdd: () => remote.add(),
              }}
              groups={groups.groups.length ? <GroupList groups={groups.groups} onOpen={showGroup} onWindow={toNewWindow} onMenu={groupMenu} onMove={groups.move} /> : undefined}
              more={tags.tags.some(({ id }) => tags.all(id).length) ? <TagList tags={tags} onShow={setShownTag} /> : undefined}
            />
          )}
          <main className="stage">
            {folderTab && (
              <div className="layer desk">
                <div className="basket-around">
                  <div ref={panesRef} className={`panes${settings.panesAbove ? ' panes-above' : ''}`}>
                    {folderTab.panes.map((pane, i) => {
                      const id = idOf(folderTab.id, i);
                      const isActive = folderTab.active === i;
                      return [
                        i > 0 && (
                          <Edge
                            key="edge"
                            label="Share of the panes"
                            isDown={settings.panesAbove}
                            onStart={() => (startedWidth.current = settings.paneShare)}
                            onMove={(by) => {
                              const all = settings.panesAbove ? panesRef.current!.clientHeight : panesRef.current!.clientWidth;
                              onSettings({ paneShare: Math.min(80, Math.max(20, startedWidth.current + (by / all) * 100)) });
                            }}
                          />
                        ),
                        <div key={id} data-part={id} className="pane-place" style={folderTab.panes.length > 1 ? { flex: `${i === 0 ? settings.paneShare : 100 - settings.paneShare} 1 0` } : undefined} onPointerDownCapture={() => !isActive && change({ do: 'pane', at: i })}>
                          <Guard name="This folder" of={pane.path}>
                            {pane.path === null ? (
                              <Home
                                places={places}
                                drives={drives}
                                pinned={pinned}
                                recent={recent}
                                theme={theme}
                                settings={settings}
                                onGo={go}
                                onOpen={(entry) => goTo(entry.path)}
                                onOpenFiles={pickFiles}
                                onOpenFolder={pickFolder}
                                onForgetRecent={() => setRecent([])}
                                onMenu={entryMenu}
                                dropTarget={dropIn(id)}
                                onProblem={say}
                                groups={groups.groups.length ? <GroupCards groups={groups.groups} onOpen={showGroup} onWindow={toNewWindow} onMenu={groupMenu} /> : undefined}
                              />
                            ) : (
                              <FolderPane
                                ref={(handle) => void (handle ? handles.current.set(id, handle) : handles.current.delete(id))}
                                id={id}
                                path={pane.path}
                                separator={start.separator}
                                theme={theme}
                                settings={settingsFor(pane.path)}
                                onSettings={onSettings}
                                view={viewOf(pane.path)}
                                onView={(next) => changeView(pane.path!, next)}
                                history={pane}
                                onBack={() => change({ do: 'back' })}
                                onForward={() => change({ do: 'forward' })}
                                onGo={goTo}
                                onAddress={(text) => goToText(text, pane.path!)}
                                onOpen={open}
                                isActive={isActive}
                                onActive={() => !isActive && change({ do: 'pane', at: i })}
                                isPinned={pinned.includes(pane.path)}
                                onPin={() => togglePin(pane.path!)}
                                wanted={wanted[id] ?? NO_PATHS}
                                onSelection={(nowSelected, nowListing) => setSeen((now) => ({ ...now, [id]: { selected: nowSelected, listing: nowListing } }))}
                                turn={turn}
                                renaming={isActive ? renaming : null}
                                onRename={work.rename}
                                onRenameEnd={() => setRenaming(null)}
                                cut={work.cut}
                                actions={actions}
                                onMenu={(at, entry) => {
                                  menuAt.current = at;
                                  // What was just clicked is selected first: the menu is about that, and not about the file before.
                                  requestAnimationFrame(() => {
                                    catchUpRef.current();
                                    setMenu({ at, ids: entry ? FOR_ENTRY : FOR_FOLDER });
                                  });
                                }}
                                onProblem={say}
                                dropTarget={dropIn(id)}
                              />
                            )}
                          </Guard>
                        </div>,
                      ];
                    })}
                  </div>
                  {settings.hasBasket && (
                    <BasketPanel
                      entries={basket.entries}
                      folder={listing && !listing.isArchive ? listing.path : null}
                      dropTarget={dropIn('basket')}
                      onCopyHere={(paths) => listing && void work.put(paths, listing.path, false)}
                      onMoveHere={(paths) => listing && void work.put(paths, listing.path, true)}
                      onPack={(entries) => listing && void work.pack(entries, listing)}
                      onSend={setSent}
                      onTake={basket.take}
                      onClear={basket.clear}
                      onShow={(entry) => showIn(folderOf(entry), entry.path)}
                      onClose={() => onSettings({ hasBasket: false })}
                      onProblem={say}
                    />
                  )}
                </div>
                {settings.hasPreview && path !== null && (
                  <>
                    <Edge label="Width of the preview" onStart={() => (startedWidth.current = settings.previewWidth)} onMove={(by) => onSettings({ previewWidth: Math.min(900, Math.max(240, startedWidth.current - by)) })} />
                    <div className="preview-place" style={{ width: settings.previewWidth }}>
                      <Guard name="The preview" of={selected[0]?.path}>
                        <Details entry={selected.length === 1 ? selected[0] : null} many={selected} theme={theme} revealLabel={revealLabel} onOpen={(entry) => open([entry], listing?.entries)} onReveal={reveal} onCopyPath={copyPath} onCopy={copyText} />
                      </Guard>
                    </div>
                  </>
                )}
              </div>
            )}
            {tabs.all.map((one) =>
              one.kind === 'file' && live.has(one.id) ? (
                <div key={one.id} className="layer" data-away={tab.id !== one.id || undefined}>
                  <Guard name="This file" of={one.entry.path}>
                    <FileView
                      entry={one.entry}
                      others={one.others}
                      theme={theme}
                      revealLabel={revealLabel}
                      onStep={stepFile}
                      onFolder={() => go(folderOf(one.entry))}
                      onReveal={reveal}
                      onCopyPath={copyPath}
                      onElsewhere={openElsewhere}
                      hasProperties={settings.hasFileProperties}
                      onProperties={() => onSettings({ hasFileProperties: !settings.hasFileProperties })}
                      onCopy={copyText}
                      onProblem={say}
                    />
                  </Guard>
                </div>
              ) : null,
            )}
          </main>
        </div>

        {drop && !drop.target && !isDraggingOut() && (
          <div className="drop" aria-hidden="true">
            <div>Drop files or a folder to open them</div>
          </div>
        )}
        <JobsPanel
          jobs={work.jobs}
          onControl={work.control}
          onAnswer={work.answer}
          onForget={work.forget}
          onShow={(job) => {
            onMade(job.place, job.made);
            if (!isSame(path, job.place)) go(job.place, 'tab');
          }}
        />
        {toast && (
          <div className="toast" role="status">
            <span>{toast.text}</span>
            {toast.action && (
              <button
                type="button"
                className="link"
                onClick={() => {
                  toast.action![1]();
                  setToast(null);
                }}
              >
                {toast.action[0]}
              </button>
            )}
            <button type="button" className="tool" aria-label="Close" onClick={() => setToast(null)}>
              <CloseIcon size={14} />
            </button>
          </div>
        )}
        {looked && (
          <QuickLook
            entry={looked}
            siblings={siblings}
            pair={pair}
            theme={theme}
            onStep={(entry) => {
              setPair(undefined);
              setLooked(entry);
              select(paneId, [entry.path]);
            }}
            onOpen={(entry) => {
              setLooked(null);
              open([entry], siblings);
            }}
            onClose={() => {
              setLooked(null);
              handles.current.get(paneId)?.focus();
            }}
          />
        )}
        {front === 'palette' && <Palette actions={actions.filter(({ id }) => id !== 'palette')} places={[...places, ...drives, ...pinned.map((folder) => ({ name: nameOf(folder), path: folder })), ...remote.servers]} onGo={(to) => goTo(to)} onClose={() => setFront(null)} />}
        {front === 'find-everywhere' && (
          <FindEverywhere
            onOpen={(entry) => {
              setFront(null);
              if (!entry.isFolder && canShow(entry.name)) openAll([entry]);
              // It was chosen by its name: a program starts, and all else opens with its usual one.
              else open([entry]);
            }}
            onShow={(entry) => {
              setFront(null);
              showIn(folderOf(entry), entry.path);
            }}
            onMenu={entryMenu}
            onClose={() => setFront(null)}
            onProblem={say}
          />
        )}
        {front === 'compare' && folderTab && listing && otherListing && (
          <Compare
            left={folderTab.active === 0 ? listing : otherListing}
            right={folderTab.active === 0 ? otherListing : listing}
            onSelect={(side, paths) => select(idOf(folderTab.id, side), paths)}
            onCopy={(from, paths) => {
              setFront(null);
              const to = folderTab.panes[1 - from].path;
              if (to) void work.put(paths, to, false);
            }}
            onClose={() => setFront(null)}
          />
        )}
        {front === 'settings' && (
          <SettingsPage
            settings={settings}
            onSettings={onSettings}
            isMac={isMac}
            version={start.version}
            commands={commandsOf(desk).map(({ id, label }) => ({ id, label, keys: keysFor(id, settings.shortcuts, isMac)[0] ?? '', usual: keysFor(id, {}, isMac)[0] ?? '' }))}
            hasRecent={recent.length > 0}
            onForgetRecent={() => setRecent([])}
            onForgetViews={() => setViews({})}
            onCheck={lookForUpdate}
            onPickFolder={api.pickFolder}
            onProblem={say}
            onClose={() => setFront(null)}
          />
        )}
        {measured !== null && (
          <DiskUse
            path={measured}
            onGo={(folder, chosen) => {
              setMeasured(null);
              showIn(folder, chosen);
            }}
            onTrash={(paths) => void work.trash(paths)}
            onDuplicates={(folder) => {
              setMeasured(null);
              setDoubled([folder]);
            }}
            onMenu={entryMenu}
            onClose={() => setMeasured(null)}
            onProblem={say}
          />
        )}
        {doubled && (
          <DuplicateFiles
            paths={doubled}
            settings={settings}
            isMac={isMac}
            onGo={(folder, chosen) => {
              setDoubled(null);
              showIn(folder, chosen);
            }}
            onTrash={(paths) => void work.trash(paths)}
            onMenu={entryMenu}
            onClose={() => setDoubled(null)}
          />
        )}
        {shownTag !== null && (
          <TaggedFiles
            tags={tags}
            first={shownTag}
            onOpen={(one) => {
              setShownTag(null);
              goTo(one);
            }}
            onShow={(one) => {
              setShownTag(null);
              showIn(folderOf(asEntry(one)), one);
            }}
            onClose={() => setShownTag(null)}
          />
        )}
        {naming && <GroupsDialog groups={groups.groups} tabs={tabs.all} group={naming === 'new' ? null : naming} onDone={nameGroup} />}
        {tidied !== null && <TidyDialog folder={tidied} isMac={isMac} tags={tags} onRun={work.tidy} onPickFolder={() => api.pickFolder().catch(() => null)} onClose={() => setTidied(null)} />}
        <NearbyAsk onProblem={say} />
        {start.isHidden && <ComesForward />}
        {sent && (
          <NearbyPanel
            paths={sent}
            onClose={() => setSent(null)}
            onShow={(made) => {
              setSent(null);
              showIn(folderOf(asEntry(made)), made);
            }}
            onProblem={say}
          />
        )}
        {menu && ('ids' in menu ? <SteadyMenu at={menu.at} all={actions} ids={menu.ids} onClose={() => setMenu(null)} /> : <Menu at={menu.at} actions={menu.actions} onClose={() => setMenu(null)} />)}
        {work.dialog}
        {remote.dialog}
        {hasUpdatePage && (
          <UpdatePage
            key={newer.version}
            version={start.version}
            newer={newer.version}
            isNeeded={newer.isNeeded}
            open={tabs.all.flatMap((one) => (one.kind === 'file' ? [one.entry.path] : []))}
            onLater={() => {
              setIsUpdating(false);
              putOff();
            }}
          />
        )}
      </div>
    </TagsContext.Provider>
  );
}
