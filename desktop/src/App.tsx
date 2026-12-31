import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ACCEPTED_EXTENSIONS } from '../../src';
import { api, type Entry, type Place, type Start } from './api';
import { Browser } from './Browser';
import { Details } from './Details';
import { dragOut, isDraggingOut } from './drag';
import { FileView } from './FileView';
import { CloseIcon, FolderIcon, SidebarIcon } from './icons';
import { useKept } from './kept';
import { canShow, collator } from './kinds';
import { inOrder, type BrowserSettings } from './order';
import { folderOf } from './paths';
import { Settings, type Theme } from './Settings';
import { Sidebar } from './Sidebar';
import { StartPage } from './StartPage';
import { pauseSlow } from './thumbnails';
import { Badge } from './Tile';
import { UpdatePage } from './UpdatePage';
import { takeReopened, useUpdate } from './useUpdate';

interface Tab {
  id: number;
  entry: Entry;
  others: Entry[];
}

interface Toast {
  text: string;
  /** What the user can do about it. */
  action?: [label: string, run: () => void];
}

/** A viewer holds the memory of its file: those not used for longest close and open again when they are looked at. */
const MOST_VIEWERS = 4;
const MOST_RECENT = 24;
const TOAST_MS = 6000;

const FIRST_SETTINGS: BrowserSettings = { layout: 'grid', sort: 'name', isReversed: false, showsAll: false, hasDetails: true };

function useDark(theme: Theme): boolean {
  const [isDark, setIsDark] = useState(() => matchMedia('(prefers-color-scheme: dark)').matches);
  useEffect(() => {
    const media = matchMedia('(prefers-color-scheme: dark)');
    const update = () => setIsDark(media.matches);
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);
  return theme === 'dark' || (theme === 'auto' && isDark);
}

export function App({ start }: { start: Start }) {
  const [mode, setMode] = useKept<Theme>('theme', 'auto');
  const theme = useDark(mode) ? 'dark' : 'light';
  const [settings, setSettings] = useKept('browser', FIRST_SETTINGS);
  const [pinned, setPinned] = useKept<string[]>('pinned', []);
  const [recent, setRecent] = useKept<Entry[]>('recent', []);
  const [hasSidebar, setHasSidebar] = useKept('sidebar', true);
  const [hasProperties, setHasProperties] = useKept('properties', false);
  const [places, setPlaces] = useState<Place[]>([]);
  /** The folders gone through, where `null` is the first page. */
  const [trail, setTrail] = useState<{ all: (string | null)[]; at: number }>({ all: [null], at: 0 });
  const [tabs, setTabs] = useState<Tab[]>([]);
  /** The ids of the tabs, the one used last first. */
  const [used, setUsed] = useState<number[]>([]);
  const [active, setActive] = useState<number | null>(null);
  const [isDropping, setIsDropping] = useState(false);
  const [hasSettings, setHasSettings] = useState(false);
  const [toast, setToast] = useState<Toast | null>(null);
  const [menu, setMenu] = useState<{ entry: Entry; x: number; y: number } | null>(null);
  const { newer, check, putOff } = useUpdate();
  const [isUpdating, setIsUpdating] = useState(false);
  const hasUpdatePage = newer !== null && (newer.isNeeded || isUpdating);
  const lookForUpdate = async () => {
    const isNewer = await check();
    setIsUpdating(isNewer);
    return isNewer;
  };
  const nextId = useRef(1);
  const path = trail.all[trail.at];
  const tab = tabs.find(({ id }) => id === active);
  const revealLabel = start.isMac ? 'Show in Finder' : 'Show in Explorer';

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    getCurrentWindow()
      .setTheme(mode === 'auto' ? null : mode)
      .catch(() => undefined);
  }, [theme, mode]);
  useEffect(() => {
    getCurrentWindow()
      .setTitle(tab ? `${tab.entry.name} – UniView` : 'UniView')
      .catch(() => undefined);
  }, [tab]);
  useEffect(() => {
    api.places().then(setPlaces, () => undefined);
  }, []);
  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(timer);
  }, [toast]);

  // In the middle of the work it only says so.
  useEffect(() => {
    if (newer && !newer.isNeeded) setToast({ text: `UniView ${newer.version} is here.`, action: ['Update', () => setIsUpdating(true)] });
  }, [newer]);

  useEffect(() => pauseSlow(active !== null), [active]);

  const say = useCallback((cause: unknown) => setToast({ text: String(cause) }), []);
  const reveal = useCallback((entry: Entry) => void api.reveal(entry.path).catch(say), [say]);
  const openElsewhere = useCallback((entry: Entry) => void api.openElsewhere(entry.path).catch(say), [say]);
  const copy = useCallback(
    (text: string) =>
      void navigator.clipboard.writeText(text).then(
        () => setToast({ text: `Copied: ${text.length > 90 ? `${text.slice(0, 90)}…` : text}` }),
        () => say('It could not be copied.'),
      ),
    [say],
  );
  const copyPath = useCallback((entry: Entry) => copy(entry.path), [copy]);

  const show = useCallback((id: number | null) => {
    setActive(id);
    if (id !== null) setUsed((now) => [id, ...now.filter((other) => other !== id)]);
  }, []);
  const remember = useCallback((entry: Entry) => setRecent((now) => [entry, ...now.filter(({ path }) => path !== entry.path)].slice(0, MOST_RECENT)), [setRecent]);

  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  /** Opens a file in a tab, or shows the tab that has it. */
  const open = useCallback(
    (entry: Entry, others: Entry[] = []) => {
      if (!canShow(entry.name)) {
        setToast({ text: `UniView cannot show “${entry.name}”.`, action: ['Open with its usual program', () => openElsewhere(entry)] });
        return;
      }
      const known = tabsRef.current.find((other) => other.entry.path === entry.path);
      const id = known?.id ?? nextId.current++;
      const next = { id, entry, others };
      const all = known ? tabsRef.current.map((other) => (other === known ? { ...next, others: others.length ? others : known.others } : other)) : [...tabsRef.current, next];
      tabsRef.current = all; // several can come at once
      setTabs(all);
      show(id);
      remember(entry);
    },
    [show, remember, openElsewhere],
  );
  const go = useCallback((to: string | null) => {
    setTrail(({ all, at }) => (all[at] === to ? { all, at } : { all: [...all.slice(0, at + 1), to], at: at + 1 }));
    setActive(null);
  }, []);
  /** Files from outside of the app: each gets a tab, and knows the others in its folder. */
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const openAll = useCallback(
    (entries: Entry[]) => {
      const folders = entries.filter(({ isFolder }) => isFolder);
      const files = entries.filter(({ isFolder }) => !isFolder);
      if (folders.length && !files.length) go(folders[0].path);
      for (const entry of files) open(entry, files.length > 1 ? files : []);
      if (files.length !== 1) return;
      const [entry] = files;
      api
        .listFolder(folderOf(entry))
        .then(({ entries: all }) => {
          const others = inOrder(all, { ...settingsRef.current, showsAll: false }).filter(({ isFolder }) => !isFolder);
          setTabs((now) => now.map((other) => (other.entry.path === entry.path ? { ...other, others } : other)));
        })
        .catch(() => undefined); // it is only for the way to the next file
    },
    [go, open],
  );

  /** A typed path can be of a folder or of a file. */
  const goTo = useCallback((to: string) => void api.fileEntry(to).then((entry) => openAll([entry]), say), [openAll, say]);

  const close = useCallback(
    (id: number) => {
      const at = tabsRef.current.findIndex((other) => other.id === id);
      const left = tabsRef.current.filter((other) => other.id !== id);
      tabsRef.current = left;
      setTabs(left);
      setUsed((now) => now.filter((other) => other !== id));
      setActive((now) => (now === id ? (left[Math.min(at, left.length - 1)]?.id ?? null) : now));
    },
    [],
  );
  const pickFiles = useCallback(() => void api.pickFiles(ACCEPTED_EXTENSIONS.map((extension) => extension.slice(1))).then(openAll, say), [openAll, say]);
  const pickFolder = useCallback(() => void api.pickFolder().then((folder) => folder && go(folder), say), [go, say]);

  // What the system and the window hand over.
  useEffect(() => {
    openAll(start.files);
    void Promise.all(takeReopened().map((before) => api.fileEntry(before).catch(() => null))).then((entries) => entries.forEach((entry) => entry && openAll([entry])));
    const stops = [
      listen<Entry[]>('open-files', ({ payload }) => openAll(payload)),
      listen<string | null>('exported', ({ payload }) => {
        if (!payload) setToast({ text: 'The file could not be saved.' });
        else setToast({ text: `Saved in your downloads as “${payload.split(/[\\/]/).pop()}”.`, action: [revealLabel, () => void api.reveal(payload).catch(say)] });
      }),
      getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (isDraggingOut()) return;
        setIsDropping(payload.type === 'enter' || payload.type === 'over');
        if (payload.type !== 'drop') return;
        void Promise.all(payload.paths.map((dropped) => api.fileEntry(dropped).catch(() => null))).then((entries) => openAll(entries.filter((entry) => entry !== null)));
      }),
    ];
    return () => stops.forEach((stop) => void stop.then((end) => end()));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const moveTrail = useCallback((by: number) => setTrail(({ all, at }) => ({ all, at: Math.min(Math.max(at + by, 0), all.length - 1) })), []);
  const stepFile = useCallback(
    (entry: Entry) => {
      if (tabsRef.current.some((other) => other.entry.path === entry.path)) return open(entry);
      setTabs((now) => now.map((other) => (other.id === active ? { ...other, entry } : other)));
      remember(entry);
    },
    [active, open, remember],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (hasUpdatePage) return;
      const isMain = start.isMac ? event.metaKey : event.ctrlKey;
      const key = event.key.toLowerCase();
      const order = [null, ...tabs.map(({ id }) => id)];
      const run = () => {
        if (event.ctrlKey && key === 'tab') return show(order[(order.indexOf(active) + (event.shiftKey ? order.length - 1 : 1)) % order.length]);
        if (isMain && key === 'o') return pickFiles();
        if (isMain && key === 'w') return active === null ? undefined : close(active);
        if (isMain && key === 'b') return setHasSidebar((now) => !now);
        if (isMain && key === 'i') return setHasProperties((now) => !now);
        if (isMain && key === ',') return setHasSettings(true);
        if (isMain && /^[1-9]$/.test(key)) return order[Number(key) - 1] === undefined ? undefined : show(order[Number(key) - 1]);
        if (key === 'f11') {
          const own = getCurrentWindow();
          return void own.isFullscreen().then((isFull) => own.setFullscreen(!isFull)).catch(() => undefined);
        }
        if (tab && event.ctrlKey && (key === 'pageup' || key === 'pagedown')) {
          const next = tab.others[tab.others.findIndex(({ path }) => path === tab.entry.path) + (key === 'pageup' ? -1 : 1)];
          return next && stepFile(next);
        }
        if (active === null && event.altKey && key === 'arrowleft') return moveTrail(-1);
        if (active === null && event.altKey && key === 'arrowright') return moveTrail(1);
        if (active === null && event.altKey && key === 'arrowup' && path) return void api.listFolder(path).then(({ parent }) => parent && go(parent), say);
        return false;
      };
      if (run() !== false) event.preventDefault();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [start.isMac, hasUpdatePage, tabs, active, tab, path, pickFiles, close, show, setHasSidebar, setHasProperties, moveTrail, stepFile, go, say]);
  // The buttons at the side of a mouse.
  useEffect(() => {
    const onButton = (event: MouseEvent) => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      if (active === null) moveTrail(event.button === 3 ? -1 : 1);
    };
    window.addEventListener('mouseup', onButton);
    return () => window.removeEventListener('mouseup', onButton);
  }, [active, moveTrail]);
  useEffect(() => {
    if (!menu) return;
    const end = () => setMenu(null);
    const events = ['pointerdown', 'blur', 'wheel', 'keydown'] as const;
    events.forEach((name) => window.addEventListener(name, end));
    return () => events.forEach((name) => window.removeEventListener(name, end));
  }, [menu]);

  const live = useMemo(() => new Set(used.slice(0, MOST_VIEWERS)), [used]);
  const openMenu = useCallback((entry: Entry, at: { x: number; y: number }) => setMenu({ entry, ...at }), []);
  const togglePin = () => path && setPinned((now) => (now.includes(path) ? now.filter((other) => other !== path) : [...now, path].sort(collator.compare)));

  return (
    <div className="app">
      <header className="tabs">
        <button type="button" className="tool" aria-pressed={hasSidebar} title="Sidebar (Ctrl+B)" aria-label="Sidebar" onClick={() => setHasSidebar((now) => !now)}>
          <SidebarIcon />
        </button>
        <div className="tab-list" role="tablist" aria-label="Open files">
          <div className="tab" role="tab" tabIndex={0} aria-selected={active === null} onClick={() => setActive(null)} onKeyDown={(e) => e.key === 'Enter' && setActive(null)}>
            <FolderIcon size={16} />
            <span className="tab-name">{path?.split(/[\\/]/).filter(Boolean).pop() ?? 'Files'}</span>
          </div>
          {tabs.map(({ id, entry }) => (
            <div
              key={id}
              className="tab"
              role="tab"
              tabIndex={0}
              aria-selected={active === id}
              title={entry.path}
              draggable
              onDragStart={(event) => dragOut(event, entry.name, [entry.path], say)}
              onClick={() => show(id)}
              onKeyDown={(e) => e.key === 'Enter' && show(id)}
              onAuxClick={(e) => e.button === 1 && close(id)}
            >
              <Badge name={entry.name} isFolder={false} />
              <span className="tab-name">{entry.name}</span>
              <button
                type="button"
                className="tab-close"
                title="Close (Ctrl+W)"
                aria-label={`Close ${entry.name}`}
                onClick={(event) => {
                  event.stopPropagation();
                  close(id);
                }}
              >
                <CloseIcon size={14} />
              </button>
            </div>
          ))}
        </div>
      </header>

      <div className="app-main">
        {hasSidebar && (
          <Sidebar
            places={places}
            pinned={pinned}
            recent={recent}
            path={path}
            isBrowsing={active === null}
            onStart={() => go(null)}
            onGo={go}
            onUnpin={(folder) => setPinned((now) => now.filter((other) => other !== folder))}
            onOpenFile={pickFiles}
            onRecent={(entry) => goTo(entry.path)}
            onSettings={() => setHasSettings(true)}
          />
        )}
        <main className="stage">
          <div className="layer" hidden={active !== null}>
            {path === null ? (
              <StartPage recent={recent} theme={theme} onOpenFile={pickFiles} onOpenFolder={pickFolder} onOpen={(entry) => goTo(entry.path)} onMenu={openMenu} onProblem={say} />
            ) : (
              <Browser
                path={path}
                separator={start.separator}
                theme={theme}
                settings={settings}
                onSettings={(change) => setSettings((now) => ({ ...now, ...change }))}
                isPinned={pinned.includes(path)}
                onPin={togglePin}
                canBack={trail.at > 0}
                canForward={trail.at < trail.all.length - 1}
                onBack={() => moveTrail(-1)}
                onForward={() => moveTrail(1)}
                onGo={goTo}
                onOpen={open}
                onMenu={openMenu}
                onProblem={say}
                details={(entry, others) => (
                  <Details entry={entry} theme={theme} revealLabel={revealLabel} onOpen={(wanted) => (wanted.isFolder ? go(wanted.path) : open(wanted, others))} onReveal={reveal} onCopyPath={copyPath} onCopy={copy} />
                )}
              />
            )}
          </div>
          {tabs.map(({ id, entry, others }) =>
            live.has(id) ? (
              <div key={id} className="layer" data-away={active !== id || undefined}>
                <FileView entry={entry} others={others} theme={theme} revealLabel={revealLabel} onStep={stepFile} onFolder={() => go(folderOf(entry))} onReveal={reveal} onCopyPath={copyPath} onElsewhere={openElsewhere} hasProperties={hasProperties} onProperties={() => setHasProperties((now) => !now)} onCopy={copy} onProblem={say} />
              </div>
            ) : null,
          )}
        </main>
      </div>

      {menu && (
        <div className="menu" role="menu" style={{ left: Math.min(menu.x, innerWidth - 240), top: Math.min(menu.y, innerHeight - 170) }} onPointerDown={(e) => e.stopPropagation()}>
          {(
            [
              ['Open', () => (menu.entry.isFolder ? go(menu.entry.path) : open(menu.entry))],
              ['Open with its usual program', () => openElsewhere(menu.entry)],
              [revealLabel, () => reveal(menu.entry)],
              ['Copy the path', () => copyPath(menu.entry)],
            ] as const
          ).map(([label, run]) => (
            <button
              key={label}
              type="button"
              role="menuitem"
              onClick={() => {
                setMenu(null);
                run();
              }}
            >
              {label}
            </button>
          ))}
        </div>
      )}
      {isDropping && (
        <div className="drop" aria-hidden="true">
          <div>Drop files or a folder to open them</div>
        </div>
      )}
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
      {hasSettings && (
        <Settings theme={mode} onTheme={setMode} isMac={start.isMac} version={start.version} hasRecent={recent.length > 0} onForgetRecent={() => setRecent([])} onCheck={lookForUpdate} onProblem={say} onClose={() => setHasSettings(false)} />
      )}
      {hasUpdatePage && (
        <UpdatePage
          key={newer.version}
          version={start.version}
          newer={newer.version}
          isNeeded={newer.isNeeded}
          open={tabs.map(({ entry }) => entry.path)}
          onLater={() => {
            setIsUpdating(false);
            putOff();
          }}
        />
      )}
    </div>
  );
}
