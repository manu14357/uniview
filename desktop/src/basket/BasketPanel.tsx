import { useId, useMemo, useState, type DragEvent, type KeyboardEvent } from 'react';
import { DownIcon, UnfoldIcon, WarningIcon } from '../around/icons';
import { dragOut } from '../drag';
import type { Entry } from '../entry';
import { plainName } from '../icon/kind';
import { CloseIcon, CopyIcon, PackIcon, SendIcon } from '../icons';
import { useKept } from '../kept';
import { folderOf } from '../paths';
import { formatSize, plural } from '../state/formats';
import { Badge } from '../Tile';
import { useRows } from '../useRows';
import { aboutBasket, BASKET_DROP } from './basket';
import { BasketIcon } from './icons';
import { useLooks, type Look } from './looks';
import './basket.css';

export interface BasketPanelProps {
  entries: Entry[];
  /** Where the files would go; `null` when no folder is shown, or one that cannot be changed. */
  folder: string | null;
  dropTarget: string | null;
  onCopyHere: (paths: string[]) => void;
  onMoveHere: (paths: string[]) => void;
  onPack: (entries: Entry[]) => void;
  onSend: (paths: string[]) => void;
  onTake: (paths: string[]) => void;
  onClear: () => void;
  /** Goes to the folder that it is in. */
  onShow: (entry: Entry) => void;
  onClose: () => void;
  onProblem: (cause: unknown) => void;
}

const ROW = 30;
const NO_PATHS: readonly string[] = [];

interface ListProps extends Pick<BasketPanelProps, 'entries' | 'onTake' | 'onShow' | 'onProblem'> {
  looks: ReadonlyMap<string, Look>;
}

function List({ entries, looks, onTake, onShow, onProblem }: ListProps) {
  const id = useId();
  const rows = useRows(entries.length, { width: 0, height: ROW });
  const [chosen, setChosen] = useState(0);
  const at = Math.min(chosen, entries.length - 1);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    const steps: Record<string, number> = { ArrowUp: at - 1, ArrowDown: at + 1, Home: 0, End: entries.length - 1 };
    if (event.key in steps) {
      const next = Math.min(Math.max(steps[event.key], 0), entries.length - 1);
      setChosen(next);
      rows.show(next);
    } else if (event.key === 'Delete' || event.key === 'Backspace') onTake([entries[at].path]);
    else if (event.key === 'Enter') onShow(entries[at]);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  return (
    <div ref={rows.ref} className="basket-list" role="listbox" aria-label="Files in the basket" tabIndex={0} aria-activedescendant={`${id}-${at}`} onScroll={rows.onScroll} onKeyDown={onKeyDown}>
      <div style={{ height: rows.total }}>
        <div style={{ transform: `translateY(${rows.offset}px)` }}>
          {entries.slice(rows.from, rows.to).map((entry, place) => {
            const index = rows.from + place;
            const look = looks.get(entry.path);
            const isGone = look !== undefined && !look.entry;
            return (
              <div
                key={entry.path}
                id={`${id}-${index}`}
                className="basket-row"
                role="option"
                aria-selected={index === at}
                aria-setsize={entries.length}
                aria-posinset={index + 1}
                data-gone={isGone || undefined}
                title={isGone ? look.problem : entry.path}
                style={{ height: ROW }}
                draggable={!isGone}
                onDragStart={(event) => dragOut(event, entry.name, [entry.path], onProblem)}
                onClick={() => setChosen(index)}
                onDoubleClick={() => onShow(entry)}
              >
                <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
                <span className="basket-name">{plainName(entry)}</span>
                <span className="basket-place">{folderOf(entry)}</span>
                {isGone ? (
                  <span className="basket-gone">
                    <WarningIcon size={13} /> Not found
                  </span>
                ) : (
                  <span className="basket-size">{entry.isFolder ? 'Folder' : formatSize((look?.entry ?? entry).size)}</span>
                )}
                <button
                  type="button"
                  className="tool basket-tool"
                  tabIndex={-1}
                  title="Take it out of the basket. The file stays where it is."
                  aria-label={`Take ${entry.name} out of the basket`}
                  onClick={(event) => {
                    event.stopPropagation();
                    onTake([entry.path]);
                  }}
                >
                  <CloseIcon size={13} />
                </button>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

/** Collects files from several folders, to do something with all of them at once. Files can be dropped on it. */
export function BasketPanel({ entries, folder, dropTarget, onCopyHere, onMoveHere, onPack, onSend, onTake, onClear, onShow, onClose, onProblem }: BasketPanelProps) {
  const [isFolded, setIsFolded] = useKept('basket-folded', false);
  const wanted = useMemo(() => (isFolded ? NO_PATHS : entries.map(({ path }) => path)), [isFolded, entries]);
  const looks = useLooks(wanted);
  // What is gone stays in the list until the user takes it out: its drive may only be away.
  const there = useMemo(() => entries.filter(({ path }) => looks.get(path)?.entry !== null), [entries, looks]);
  const gone = entries.length - there.length;
  const paths = there.map(({ path }) => path);
  const isOff = !there.length;
  const isNowhere = isOff || folder === null;
  const nowhere = folder === null ? 'Go to a folder first' : folder;
  const fold = isFolded ? 'Show what is in the basket' : 'Show one line';

  const onDragAll = (event: DragEvent<HTMLElement>) => {
    if (isOff) return event.preventDefault();
    dragOut(event, there.length > 1 ? plural(there.length, 'item') : there[0].name, paths, onProblem);
  };
  return (
    <section className="basket" aria-label="Basket" data-part="basket" data-drop={BASKET_DROP} data-target={dropTarget === BASKET_DROP || undefined} data-own-keys="">
      <header className="basket-head">
        <span className="basket-all" draggable={!isOff} title={isOff ? undefined : 'Drag all of them from here'} onDragStart={onDragAll}>
          <BasketIcon size={17} />
          <strong>Basket</strong>
          <span role="status">{aboutBasket(entries)}</span>
        </span>
        {gone > 0 && (
          <button type="button" className="link" title="Takes those out that were not found" onClick={() => onTake(entries.filter((entry) => !there.includes(entry)).map(({ path }) => path))}>
            Take out {gone.toLocaleString('en-US')} not found
          </button>
        )}
        <button type="button" className="tool basket-tool" aria-expanded={!isFolded} title={fold} aria-label={fold} onClick={() => setIsFolded(!isFolded)}>
          {isFolded ? <UnfoldIcon size={15} /> : <DownIcon size={15} />}
        </button>
        <button type="button" className="tool basket-tool" title="Close. The basket keeps what is in it." aria-label="Close the basket" onClick={onClose}>
          <CloseIcon size={15} />
        </button>
      </header>
      {!isFolded && (
        <>
          {entries.length ? <List entries={entries} looks={looks} onTake={onTake} onShow={onShow} onProblem={onProblem} /> : <p className="basket-empty">Drop files here from any folder. They stay where they are until you copy or move them.</p>}
          <footer className="basket-foot">
            <button type="button" className="button button-main" disabled={isNowhere} title={nowhere} onClick={() => onCopyHere(paths)}>
              <CopyIcon size={15} /> Copy here
            </button>
            <button type="button" className="button" disabled={isNowhere} title={nowhere} onClick={() => onMoveHere(paths)}>
              Move here
            </button>
            <button type="button" className="button" disabled={isNowhere} title={nowhere} onClick={() => onPack(there)}>
              <PackIcon size={15} /> Pack…
            </button>
            <button type="button" className="button" disabled={isOff} onClick={() => onSend(paths)}>
              <SendIcon size={15} /> Send nearby
            </button>
            <span className="basket-space" />
            <button type="button" className="button" disabled={!entries.length} title="Empties the basket. The files stay where they are." onClick={onClear}>
              Clear
            </button>
          </footer>
        </>
      )}
    </section>
  );
}
