import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { api } from '../api';
import type { Entry } from '../entry';
import { UpIcon } from '../icons';
import { formatDate, formatSize, plural } from '../state/formats';
import { Badge } from '../Tile';
import type { Listing } from '../types';
import { useRows } from '../useRows';
import { FactsLook } from './FactsLook';
import './look.css';

const ROW = 32;
/** More than these nobody looks through here. */
const MOST = 1000;

/** The sum of what is in a folder itself: `2 folders · 14 files · 3.2 MB`. */
export function sumOf({ entries, isCut }: Pick<Listing, 'entries' | 'isCut'>): string {
  const files = entries.filter(({ isFolder }) => !isFolder);
  const folders = entries.length - files.length;
  const size = files.reduce((sum, entry) => sum + entry.size, 0);
  const parts = [folders > 0 && plural(folders, 'folder'), files.length > 0 && plural(files.length, 'file'), files.length > 0 && formatSize(size)].filter(Boolean);
  return parts.length ? `${isCut ? 'More than ' : ''}${parts.join(' · ')}` : 'Nothing in here';
}

interface ArchiveLookProps {
  entry: Entry;
  theme: 'light' | 'dark';
  isSmall?: boolean;
}

/** What is in a folder or an archive. A click on a folder goes into it. */
export function ArchiveLook({ entry, theme, isSmall = false }: ArchiveLookProps) {
  const [path, setPath] = useState(entry.path);
  const [listing, setListing] = useState<Listing | null>(null);
  const [problem, setProblem] = useState('');
  /** The folders above, and which of their folders was gone into. */
  const way = useRef<{ path: string; name: string }[]>([]);
  /** What gets the keys in the next list: a name, or the list itself when it is empty. */
  const toFocus = useRef<string | null>(null);

  useEffect(() => {
    let isCurrent = true;
    setProblem('');
    api.listFolder(path).then(
      (found) => isCurrent && setListing(found),
      (cause) => isCurrent && setProblem(String(cause)),
    );
    return () => {
      isCurrent = false;
    };
  }, [path, entry.modified]);

  const shown = useMemo(() => {
    const entries = listing?.entries ?? [];
    return [...entries.filter(({ isFolder }) => isFolder), ...entries.filter(({ isFolder }) => !isFolder)].slice(0, MOST);
  }, [listing]);
  const isThere = listing !== null;
  const isInside = path !== entry.path;
  const into = ({ name, path: to }: Entry) => {
    way.current.push({ path, name });
    toFocus.current = '';
    setPath(to);
  };
  const out = () => {
    const before = way.current.pop();
    if (!before) return;
    toFocus.current = before.name;
    setPath(before.path);
  };

  if (!isThere) {
    if (problem) return <FactsLook entry={entry} theme={theme} note={`What is inside cannot be shown. ${problem}`} />;
    return (
      <div className="look-waiting" role="status">
        <span className="spinner" role="img" aria-label="Reading" />
      </div>
    );
  }
  // The name of the archive, and the way inside of it.
  const inside = path.slice(entry.path.length).split(/[\\/]/).filter(Boolean);
  return (
    <div className="inside" data-small={isSmall || undefined} aria-label={`What is in ${entry.name}`} role="group">
      <div className="inside-bar">
        {isInside && (
          <button type="button" className="tool" title="Back out (Backspace)" aria-label="Back out" onClick={out}>
            <UpIcon size={16} />
          </button>
        )}
        {(isInside || isSmall) && <strong title={path}>{isInside ? inside.join(' › ') : ''}</strong>}
        <span>{sumOf(listing)}</span>
      </div>
      {problem && (
        <p className="look-note" role="alert">
          {problem}
        </p>
      )}
      <Rows key={listing.path} entries={shown} isSmall={isSmall} first={toFocus.current} onInto={into} onOut={isInside ? out : undefined} />
      {listing.entries.length > shown.length && <p className="look-note">Only the first {MOST.toLocaleString('en-US')} are shown here. Open it to see all of them.</p>}
    </div>
  );
}

interface RowsProps {
  entries: readonly Entry[];
  isSmall: boolean;
  /** The name that gets the keys, or the list when it is empty. `null` leaves them where they are. */
  first: string | null;
  onInto: (folder: Entry) => void;
  onOut?: () => void;
}

function Rows({ entries, isSmall, first, onInto, onOut }: RowsProps) {
  const rows = useRows(entries.length, { width: 0, height: ROW });
  const { ref, show } = rows;
  useEffect(() => {
    if (first === null) return;
    const at = first ? entries.findIndex(({ name }) => name === first) : -1;
    if (at >= 0) show(at);
    requestAnimationFrame(() => {
      const button = at < 0 ? null : ref.current?.querySelector<HTMLElement>(`[data-at="${at}"]`);
      (button ?? ref.current)?.focus({ preventScroll: true });
    });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- each folder has a list of its own
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Backspace' && onOut) {
      event.preventDefault();
      event.stopPropagation();
      return onOut();
    }
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    const own = (event.target as HTMLElement).closest<HTMLElement>('[data-at]')?.dataset.at;
    if (!by || own === undefined) return;
    const folders = entries.filter(({ isFolder }) => isFolder).length;
    const next = Number(own) + by;
    // Only folders can be gone into, and they come first.
    event.preventDefault();
    if (next < 0 || next >= folders) return;
    show(next);
    requestAnimationFrame(() => ref.current?.querySelector<HTMLElement>(`[data-at="${next}"]`)?.focus({ preventScroll: true }));
  };
  const cells = (entry: Entry) => (
    <>
      <Badge name={entry.name} isFolder={entry.isFolder} />
      <span className="inside-name">{entry.name}</span>
      {!isSmall && <span className="inside-date">{formatDate(entry.modified)}</span>}
      <span className="inside-size">{entry.isFolder ? '' : formatSize(entry.size)}</span>
    </>
  );
  return (
    <div ref={ref} className="inside-list" tabIndex={0} role="list" aria-label="Files" onScroll={rows.onScroll} onKeyDown={onKeyDown}>
      <div style={{ height: rows.total }}>
        <div style={{ transform: `translateY(${rows.offset}px)` }}>
          {entries.slice(rows.from, rows.to).map((entry, place) => (
            <div key={entry.path} role="listitem" title={entry.name}>
              {entry.isFolder ? (
                <button type="button" className="inside-row" data-at={rows.from + place} style={{ height: ROW }} onClick={() => onInto(entry)}>
                  {cells(entry)}
                </button>
              ) : (
                <div className="inside-row" style={{ height: ROW }}>
                  {cells(entry)}
                </div>
              )}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
