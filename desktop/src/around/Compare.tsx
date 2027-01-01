import { useMemo, useState, type KeyboardEvent } from 'react';
import { CloseIcon, CopyIcon } from '../icons';
import { formatDate, formatSize, plural } from '../state/formats';
import { Badge } from '../Tile';
import type { Listing } from '../types';
import { useRows } from '../useRows';
import { compareFolders, type Difference, type Pair } from './comparing';
import { Modal } from './Modal';
import { nameOf } from './places';
import './around.css';

export interface CompareProps {
  left: Listing;
  right: Listing;
  /** Selects files in one of the two folders. */
  onSelect: (side: 0 | 1, paths: string[]) => void;
  /** Copies files from one of them to the other. */
  onCopy: (from: 0 | 1, paths: string[]) => void;
  onClose: () => void;
}

const ROW = 34;
const WORDS: [difference: Difference, label: string, meaning: string][] = [
  ['only-left', 'Only left', 'Only in the left folder'],
  ['only-right', 'Only right', 'Only in the right folder'],
  ['newer-left', 'Newer left', 'The left one is newer'],
  ['newer-right', 'Newer right', 'The right one is newer'],
  ['other', 'Different', 'The same time, but not the same size or kind'],
  ['same', 'Same', 'The same size and time. What is inside of folders is not compared.'],
];
const WORDS_OF = new Map(WORDS.map(([difference, label, meaning]) => [difference, { label, meaning }]));

/** There can be `a` and `A`, and then only the paths tell them apart. */
const keyOf = ({ left, right }: Pair) => (left ?? right)!.path;

function Side({ entry }: { entry: Pair['left'] }) {
  if (!entry) return <span role="cell" className="compare-none" />;
  return (
    <span role="cell" title={entry.path}>
      {[!entry.isFolder && formatSize(entry.size), formatDate(entry.modified)].filter(Boolean).join(' · ')}
    </span>
  );
}

/** What two folders have in common, and what not. */
export function Compare({ left, right, onSelect, onCopy, onClose }: CompareProps) {
  const pairs = useMemo(() => compareFolders(left.entries, right.entries), [left, right]);
  const counts = useMemo(() => {
    const all = new Map<Difference, number>();
    for (const { difference } of pairs) all.set(difference, (all.get(difference) ?? 0) + 1);
    return all;
  }, [pairs]);
  const [filter, setFilter] = useState<Difference | 'all'>('all');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const shown = useMemo(() => (filter === 'all' ? pairs : pairs.filter(({ difference }) => difference === filter)), [pairs, filter]);
  const rows = useRows(shown.length, { width: 0, height: ROW });

  const picked = pairs.filter((pair) => chosen.has(keyOf(pair)));
  const [lefts, rights] = [picked.flatMap(({ left: entry }) => entry?.path ?? []), picked.flatMap(({ right: entry }) => entry?.path ?? [])];
  const isAllChosen = shown.length > 0 && shown.every((pair) => chosen.has(keyOf(pair)));
  const choose = (some: Pair[], isOn: boolean) =>
    setChosen((now) => {
      const next = new Set(now);
      for (const pair of some) {
        if (isOn) next.add(keyOf(pair));
        else next.delete(keyOf(pair));
      }
      return next;
    });
  const show = (next: Difference | 'all') => {
    setFilter(next);
    if (rows.ref.current) rows.ref.current.scrollTop = 0;
  };
  /** What is asked while copying is behind this dialog, so it does not stay. */
  const copy = (from: 0 | 1, paths: string[]) => {
    onCopy(from, paths);
    onClose();
  };
  const select = () => {
    if (lefts.length) onSelect(0, lefts);
    if (rights.length) onSelect(1, rights);
    onClose();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    const at = (event.target as HTMLElement).closest<HTMLElement>('[data-at]')?.dataset.at;
    if (!by || at === undefined) return;
    event.preventDefault();
    event.currentTarget.querySelector<HTMLElement>(`[data-at="${Number(at) + by}"] input`)?.focus();
  };

  return (
    <Modal className="compare" label="Compare two folders" onCancel={onClose}>
      <div className="modal-inner compare-inner">
        <header className="modal-head">
          <h1>Compare two folders</h1>
          <button type="button" className="tool" title="Close" aria-label="Close" onClick={onClose}>
            <CloseIcon />
          </button>
        </header>
        <div className="compare-chips" role="group" aria-label="What is shown">
          <button type="button" className="chip" data-first aria-pressed={filter === 'all'} onClick={() => show('all')}>
            All <span>{pairs.length.toLocaleString()}</span>
          </button>
          {WORDS.filter(([difference]) => counts.has(difference)).map(([difference, label, meaning]) => (
            <button key={difference} type="button" className="chip" title={meaning} aria-pressed={filter === difference} onClick={() => show(filter === difference ? 'all' : difference)}>
              {label} <span>{counts.get(difference)!.toLocaleString()}</span>
            </button>
          ))}
        </div>
        {(left.isCut || right.isCut) && <p className="compare-note">There are more files than are shown here, so some can be missing in this list.</p>}
        <div className="compare-heads">
          <input type="checkbox" aria-label="Choose all that are shown" disabled={!shown.length} checked={isAllChosen} onChange={(event) => choose(shown, event.target.checked)} />
          <span>Name</span>
          <span title={left.path}>{nameOf(left.path)}</span>
          <span />
          <span title={right.path}>{nameOf(right.path)}</span>
        </div>
        <div ref={rows.ref} className="compare-table" role="table" aria-label="Files in the two folders" aria-rowcount={shown.length} onScroll={rows.onScroll} onKeyDown={onKeyDown}>
          <div style={{ height: rows.total }}>
            <div role="rowgroup" style={{ transform: `translateY(${rows.offset}px)` }}>
              {shown.slice(rows.from, rows.to).map((pair, place) => {
                const at = rows.from + place;
                const key = keyOf(pair);
                const { label, meaning } = WORDS_OF.get(pair.difference)!;
                return (
                  <label key={key} className="compare-row" role="row" aria-rowindex={at + 1} data-at={at} data-difference={pair.difference} style={{ height: ROW }}>
                    <span role="cell">
                      <input type="checkbox" aria-label={`${pair.name}: ${meaning}`} checked={chosen.has(key)} onChange={(event) => choose([pair], event.target.checked)} />
                    </span>
                    <span role="cell" className="compare-name" title={pair.name}>
                      <Badge name={pair.name} isFolder={pair.isFolder} />
                      <span>{pair.name}</span>
                    </span>
                    <Side entry={pair.left} />
                    <span role="cell" className="compare-sign" title={meaning}>
                      {label}
                    </span>
                    <Side entry={pair.right} />
                  </label>
                );
              })}
            </div>
          </div>
          {!shown.length && <p className="compare-note">Both folders are empty.</p>}
        </div>
        <footer className="modal-buttons">
          <span className="compare-sum" role="status">
            {picked.length ? `${plural(picked.length, 'item')} chosen` : 'Choose what to copy'}
          </span>
          <button type="button" className="button" disabled={!picked.length} onClick={select}>
            Select in the folders
          </button>
          <button type="button" className="button" disabled={!rights.length || left.isArchive} title={left.isArchive ? 'Nothing can be changed inside of an archive' : undefined} onClick={() => copy(1, rights)}>
            <CopyIcon size={15} /> Copy {rights.length ? `${rights.length.toLocaleString()} ` : ''}to the left
          </button>
          <button type="button" className="button button-main" disabled={!lefts.length || right.isArchive} title={right.isArchive ? 'Nothing can be changed inside of an archive' : undefined} onClick={() => copy(0, lefts)}>
            <CopyIcon size={15} /> Copy {lefts.length ? `${lefts.length.toLocaleString()} ` : ''}to the right
          </button>
        </footer>
      </div>
    </Modal>
  );
}
