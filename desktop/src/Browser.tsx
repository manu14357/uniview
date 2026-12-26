import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { api, type Entry, type Folder } from './api';
import { Badge, Tile } from './Tile';
import { BackIcon, CloseIcon, ForwardIcon, GridIcon, ListIcon, PanelIcon, PinIcon, RefreshIcon, SearchIcon, UpIcon } from './icons';
import { canShow, collator, formatDate, formatSize, GROUPS, kindOf, type Group } from './kinds';
import { useRows } from './useRows';

export interface BrowserSettings {
  layout: 'grid' | 'list';
  sort: 'name' | 'modified' | 'size' | 'kind';
  isReversed: boolean;
  /** Also files that UniView cannot show. */
  showsAll: boolean;
  hasDetails: boolean;
}

const CARD = { width: 176, height: 188 };
const ROW = { width: 0, height: 38 };
/** Asked for once the user stops typing. */
const SEARCH_MS = 250;

const COMPARE: Record<BrowserSettings['sort'], (a: Entry, b: Entry) => number> = {
  name: (a, b) => collator.compare(a.name, b.name),
  modified: (a, b) => b.modified - a.modified,
  size: (a, b) => b.size - a.size,
  kind: (a, b) => collator.compare(kindOf(a.name).label, kindOf(b.name).label),
};

/** Folders first, and then the files in the order that the user wants. */
export function inOrder(entries: Entry[], { sort, isReversed, showsAll }: BrowserSettings): Entry[] {
  const turn = isReversed ? -1 : 1;
  return entries
    .filter(({ isFolder, name }) => isFolder || showsAll || canShow(name))
    .sort((a, b) => Number(b.isFolder) - Number(a.isFolder) || turn * COMPARE[sort](a, b) || collator.compare(a.name, b.name));
}

/** The folders above, to go to one of them, or the whole path to type another one. */
function PathBar({ path, separator, onGo }: { path: string; separator: string; onGo: (path: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const steps = useMemo(() => {
    const isShare = path.startsWith('\\\\');
    const pieces = path.split(separator).filter(Boolean);
    const start = isShare ? '\\\\' : path.startsWith('/') ? '/' : '';
    const all = pieces.map((name, i) => ({ name, path: start + pieces.slice(0, i + 1).join(separator) + (i === 0 && !start ? separator : '') }));
    // A share is a server and a name: the server alone is no folder.
    return isShare && all.length > 1 ? [{ name: `\\\\${pieces[0]}\\${pieces[1]}`, path: all[1].path }, ...all.slice(2)] : all;
  }, [path, separator]);
  if (typed !== null) {
    return (
      <form
        className="path path-typed"
        onSubmit={(event) => {
          event.preventDefault();
          onGo(typed.trim().replace(/^"|"$/g, ''));
          setTyped(null);
        }}
      >
        <input autoFocus value={typed} aria-label="Path of a folder or file" spellCheck={false} onFocus={(e) => e.target.select()} onChange={(e) => setTyped(e.target.value)} onBlur={() => setTyped(null)} onKeyDown={(e) => e.key === 'Escape' && setTyped(null)} />
      </form>
    );
  }
  return (
    <nav className="path" aria-label="Folders above" title="Click beside the names to type a path" onClick={(event) => event.target === event.currentTarget && setTyped(path)}>
      {steps.map((step, i) => (
        <span key={step.path} className="step">
          {i > 0 && <span className="step-mark">›</span>}
          <button type="button" aria-current={i === steps.length - 1 || undefined} onClick={() => (i === steps.length - 1 ? setTyped(path) : onGo(step.path))}>
            {step.name}
          </button>
        </span>
      ))}
    </nav>
  );
}

interface BrowserProps {
  path: string;
  separator: string;
  theme: 'light' | 'dark';
  settings: BrowserSettings;
  onSettings: (change: Partial<BrowserSettings>) => void;
  isPinned: boolean;
  onPin: () => void;
  canBack: boolean;
  canForward: boolean;
  onBack: () => void;
  onForward: () => void;
  onGo: (path: string) => void;
  /** Opens a file, with the others it was shown with. */
  onOpen: (entry: Entry, others: Entry[]) => void;
  onMenu: (entry: Entry, at: { x: number; y: number }) => void;
  details: (entry: Entry | null, others: Entry[]) => ReactNode;
}

export function Browser({ path, separator, theme, settings, onSettings, isPinned, onPin, canBack, canForward, onBack, onForward, onGo, onOpen, onMenu, details }: BrowserProps) {
  const [folder, setFolder] = useState<Folder | null>(null);
  const [problem, setProblem] = useState('');
  const [words, setWords] = useState('');
  const [found, setFound] = useState<Folder | null>(null);
  const [isBelow, setIsBelow] = useState(false);
  const [group, setGroup] = useState<Group | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [turn, setTurn] = useState(0);
  const [isLoading, setIsLoading] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const { layout } = settings;

  // Another folder starts from its top, without the search in the one before.
  useEffect(() => {
    setFolder(null);
    setWords('');
    setGroup(null);
    setSelected(null);
  }, [path]);
  useEffect(() => {
    let isCurrent = true;
    setProblem('');
    // A quick answer shows no sign of waiting.
    const slow = setTimeout(() => isCurrent && setIsLoading(true), 200);
    api
      .listFolder(path)
      .then(
        (next) => isCurrent && setFolder(next),
        (cause) => isCurrent && setProblem(String(cause)),
      )
      .finally(() => {
        clearTimeout(slow);
        if (isCurrent) setIsLoading(false);
      });
    return () => {
      isCurrent = false;
      clearTimeout(slow);
    };
  }, [path, turn]);
  // Files may have changed while the window was not in use.
  useEffect(() => {
    const again = () => setTurn((n) => n + 1);
    window.addEventListener('focus', again);
    return () => window.removeEventListener('focus', again);
  }, []);
  useEffect(() => {
    setFound(null);
    const wanted = words.trim();
    if (!isBelow || wanted.length < 2) return;
    let isCurrent = true;
    const timer = setTimeout(() => {
      setIsLoading(true);
      api
        .search(path, wanted)
        .then((result) => isCurrent && setFound(result))
        .catch((cause) => isCurrent && setProblem(String(cause)))
        .finally(() => isCurrent && setIsLoading(false));
    }, SEARCH_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [path, words, isBelow, turn]);

  const isSearch = isBelow && words.trim().length >= 2;
  const all = useMemo(() => {
    const own = words.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const entries = isSearch ? (found?.entries ?? []) : (folder?.entries ?? []).filter(({ name }) => own.every((word) => name.toLowerCase().includes(word)));
    return inOrder(entries, settings);
  }, [folder, found, isSearch, words, settings]);
  const counts = useMemo(() => {
    const sum = new Map<Group, number>();
    for (const { name, isFolder } of all) if (!isFolder) sum.set(kindOf(name).group, (sum.get(kindOf(name).group) ?? 0) + 1);
    return sum;
  }, [all]);
  const shown = useMemo(() => (group ? all.filter(({ name, isFolder }) => !isFolder && kindOf(name).group === group) : all), [all, group]);
  const files = useMemo(() => shown.filter(({ isFolder, name }) => !isFolder && canShow(name)), [shown]);
  const at = shown.findIndex((entry) => entry.path === selected);
  const rows = useRows(shown.length, layout === 'grid' ? CARD : ROW);
  const { show, ref } = rows;
  const hiddenFiles = folder && !settings.showsAll && !isSearch ? folder.entries.filter(({ isFolder, name }) => !isFolder && !canShow(name)).length : 0;

  const open = useCallback((entry: Entry) => (entry.isFolder ? onGo(entry.path) : onOpen(entry, files)), [onGo, onOpen, files]);

  const onKeyDown = (event: KeyboardEvent) => {
    const { columns } = rows;
    const steps: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: columns, ArrowUp: -columns, PageDown: columns * 4, PageUp: -columns * 4 };
    let next: number | null = null;
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key in steps && (layout === 'grid' || !/Left|Right/.test(event.key))) next = at < 0 ? 0 : at + steps[event.key];
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = shown.length - 1;
    else if ((event.key === 'Enter' || event.key === ' ') && at >= 0) {
      event.preventDefault();
      if (event.key === 'Enter') open(shown[at]);
      else onSettings({ hasDetails: !settings.hasDetails });
      return;
    } else if (event.key.length === 1) {
      // A letter goes to the next name that starts with it.
      const letter = event.key.toLowerCase();
      const order = [...shown.keys()].map((i) => (i + at + 1) % shown.length);
      next = order.find((i) => shown[i].name.toLowerCase().startsWith(letter)) ?? null;
    }
    if (next === null || !shown.length) return;
    event.preventDefault();
    next = Math.min(Math.max(next, 0), shown.length - 1);
    setSelected(shown[next].path);
    show(next);
  };

  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        searchRef.current?.select();
      } else if (event.key === 'F5') {
        event.preventDefault();
        setTurn((n) => n + 1);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const place = (entry: Entry) => (isSearch ? entry.path.slice(path.length, -entry.name.length).replace(/^[\\/]|[\\/]$/g, '') : '');
  const itemProps = (entry: Entry) => ({
    role: 'option',
    'aria-selected': entry.path === selected,
    title: entry.path,
    'data-dim': (!entry.isFolder && !canShow(entry.name)) || undefined,
    onClick: () => setSelected(entry.path),
    onDoubleClick: () => open(entry),
    onContextMenu: (event: React.MouseEvent) => {
      event.preventDefault();
      setSelected(entry.path);
      onMenu(entry, { x: event.clientX, y: event.clientY });
    },
  });
  const heads: [BrowserSettings['sort'], string][] = [
    ['name', 'Name'],
    ['modified', 'Changed'],
    ['kind', 'Kind'],
    ['size', 'Size'],
  ];
  const sortBy = (sort: BrowserSettings['sort']) => onSettings(sort === settings.sort ? { isReversed: !settings.isReversed } : { sort, isReversed: false });

  return (
    <div className="browser">
      <div className="bar">
        <div className="bar-group">
          <button type="button" className="tool" title="Back (Alt+←)" aria-label="Back" disabled={!canBack} onClick={onBack}>
            <BackIcon />
          </button>
          <button type="button" className="tool" title="Forward (Alt+→)" aria-label="Forward" disabled={!canForward} onClick={onForward}>
            <ForwardIcon />
          </button>
          <button type="button" className="tool" title="Folder above (Alt+↑)" aria-label="Folder above" disabled={!folder?.parent} onClick={() => folder?.parent && onGo(folder.parent)}>
            <UpIcon />
          </button>
        </div>
        <PathBar path={folder?.path ?? path} separator={separator} onGo={onGo} />
        <label className="search">
          <SearchIcon size={16} />
          <input ref={searchRef} value={words} placeholder={isBelow ? 'Search all folders below' : 'Search in this folder'} aria-label="Search" spellCheck={false} onChange={(e) => setWords(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && setWords('')} />
          {words && (
            <button type="button" aria-label="Clear the search" onClick={() => setWords('')}>
              <CloseIcon size={14} />
            </button>
          )}
          <button type="button" className="search-below" aria-pressed={isBelow} title="Also search the folders below" onClick={() => setIsBelow((v) => !v)}>
            Subfolders
          </button>
        </label>
        <div className="bar-group">
          <button type="button" className="tool" aria-pressed={isPinned} title={isPinned ? 'Unpin this folder' : 'Pin this folder to the sidebar'} aria-label="Pin this folder" onClick={onPin}>
            <PinIcon />
          </button>
          <button type="button" className="tool" title="Look again (F5)" aria-label="Look again" onClick={() => setTurn((n) => n + 1)}>
            <RefreshIcon />
          </button>
          <button type="button" className="tool" title={layout === 'grid' ? 'Show as a list' : 'Show as pictures'} aria-label={layout === 'grid' ? 'Show as a list' : 'Show as pictures'} onClick={() => onSettings({ layout: layout === 'grid' ? 'list' : 'grid' })}>
            {layout === 'grid' ? <ListIcon /> : <GridIcon />}
          </button>
          <button type="button" className="tool" aria-pressed={settings.hasDetails} title="Preview (Space)" aria-label="Preview" onClick={() => onSettings({ hasDetails: !settings.hasDetails })}>
            <PanelIcon />
          </button>
        </div>
      </div>

      <div className="filters">
        <button type="button" className="chip" aria-pressed={group === null} onClick={() => setGroup(null)}>
          All
        </button>
        {GROUPS.filter(([key]) => counts.has(key) || key === group).map(([key, label]) => (
          <button key={key} type="button" className="chip" aria-pressed={group === key} onClick={() => setGroup(group === key ? null : key)}>
            {label} <span>{counts.get(key) ?? 0}</span>
          </button>
        ))}
        <span className="filters-space" />
        {layout === 'grid' && (
          <label className="sort">
            Sort by
            <select value={settings.sort} onChange={(e) => onSettings({ sort: e.target.value as BrowserSettings['sort'], isReversed: false })}>
              {heads.map(([key, label]) => (
                <option key={key} value={key}>
                  {label}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>

      <div className="browser-main">
        <div className="files">
          {layout === 'list' && (
            <div className="heads">
              {heads.map(([key, label]) => (
                <button key={key} type="button" className={`cell-${key}`} aria-sort={settings.sort === key ? (settings.isReversed ? 'descending' : 'ascending') : undefined} onClick={() => sortBy(key)}>
                  {label}
                </button>
              ))}
            </div>
          )}
          <div ref={ref} className={`scroll scroll-${layout}`} role="listbox" aria-label="Files" tabIndex={0} onScroll={rows.onScroll} onKeyDown={onKeyDown}>
            <div style={{ height: rows.total, position: 'relative' }}>
              <div className={layout} style={{ transform: `translateY(${rows.offset}px)`, gridTemplateColumns: layout === 'grid' ? `repeat(${rows.columns}, 1fr)` : undefined }}>
                {shown.slice(rows.from, rows.to).map((entry) =>
                  layout === 'grid' ? (
                    <div key={entry.path} className="card" {...itemProps(entry)}>
                      <Tile entry={entry} theme={theme} />
                      <span className="card-name">{entry.name}</span>
                      <span className="card-about">{place(entry) || (entry.isFolder ? 'Folder' : `${kindOf(entry.name).label} · ${formatSize(entry.size)}`)}</span>
                    </div>
                  ) : (
                    <div key={entry.path} className="row" {...itemProps(entry)}>
                      <span className="cell-name">
                        <Badge name={entry.name} isFolder={entry.isFolder} />
                        <span className="row-name">{entry.name}</span>
                        {place(entry) && <span className="row-place">{place(entry)}</span>}
                      </span>
                      <span className="cell-modified">{formatDate(entry.modified)}</span>
                      <span className="cell-kind">{entry.isFolder ? 'Folder' : kindOf(entry.name).label}</span>
                      <span className="cell-size">{entry.isFolder ? '' : formatSize(entry.size)}</span>
                    </div>
                  ),
                )}
              </div>
            </div>
            {!shown.length && (
              <div className="nothing" role="status">
                {problem ? (
                  <>
                    <strong>This folder cannot be shown</strong>
                    <span>{problem}</span>
                  </>
                ) : isLoading || (!folder && !isSearch) ? (
                  <span className="spinner" aria-label="Reading" />
                ) : (
                  <>
                    <strong>{words ? 'Nothing found' : 'No files to show here'}</strong>
                    {hiddenFiles > 0 && <span>{hiddenFiles === 1 ? 'One file is' : `${hiddenFiles} files are`} of a kind that UniView cannot show.</span>}
                  </>
                )}
              </div>
            )}
          </div>
          <div className="foot">
            <span>
              {shown.length.toLocaleString()} {shown.length === 1 ? 'item' : 'items'}
              {(isSearch ? found?.isCut : folder?.isCut) && ', and more that are not listed'}
              {isLoading && shown.length > 0 && ' · reading…'}
            </span>
            {hiddenFiles > 0 && (
              <button type="button" className="link" onClick={() => onSettings({ showsAll: true })}>
                Show {hiddenFiles.toLocaleString()} other {hiddenFiles === 1 ? 'file' : 'files'}
              </button>
            )}
            {settings.showsAll && (
              <button type="button" className="link" onClick={() => onSettings({ showsAll: false })}>
                Hide files that UniView cannot show
              </button>
            )}
          </div>
        </div>
        {settings.hasDetails && details(at >= 0 ? shown[at] : null, files)}
      </div>
    </div>
  );
}
