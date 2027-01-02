import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type DragEvent } from 'react';
import { api } from '../api';
import { dragOut } from '../drag';
import type { Entry } from '../entry';
import { plainName } from '../icon/kind';
import { formatDate, formatSize, plural } from '../state/formats';
import { arrange } from '../state/order';
import { NOTHING } from '../state/selection';
import type { Listing, Point } from '../types';
import { kindLabel, Picture } from './cells';
import { rowHeight, textScale } from './columns';
import { isSamePlace, stepsOf } from './crumbs';
import type { Flow } from './layout';
import { SmallRow } from './ListView';
import { Scroller, type Hands, type ScrollerHandle } from './Scroller';
import { cellOf, scrollerOf, type ViewProps } from './views';

/** A folder that the arrow keys only pass is not read. */
const PAUSE_MS = 80;
/** So long after the first click a second one can come. */
const DOUBLE_MS = 600;
/** So long the columns take to their new place. */
const SLIDE_MS = 500;

interface ColumnsViewProps extends ViewProps {
  separator: string;
  listing: Listing | null;
  /** Counts up when the folders are to be read again. */
  turn: number;
  selected: readonly Entry[];
  /** Goes to a folder with one of its entries selected, and shows its menu if it is asked for. */
  onPick: (folder: string, entry: Entry, menuAt?: Point) => void;
  onOpen: (entry: Entry) => void;
  onProblem: (cause: unknown) => void;
}

interface ColumnProps {
  pane: ColumnsViewProps;
  path: string;
  /** Leads on to the next column. */
  marked: string | null;
  isCurrent: boolean;
  /** Before the folder of the pane, and not behind it. */
  isAbove: boolean;
}

const none = () => '';
const isStill = () => document.documentElement.dataset.still !== undefined || matchMedia('(prefers-reduced-motion: reduce)').matches;

/** One folder. That of the pane has what the pane knows, and the others read for themselves. */
function FolderColumn({ pane, path, marked, isCurrent, isAbove }: ColumnProps) {
  const { listing, turn, settings, view, onPick, onProblem, scroller } = pane;
  const { showsHidden } = settings;
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [problem, setProblem] = useState('');
  const ownScroller = useRef<ScrollerHandle>(null);
  /** For what it was read last. */
  const read = useRef('');
  const isGiven = isCurrent && listing !== null;

  useEffect(() => {
    const wanted = `${turn} ${showsHidden}`;
    if (isCurrent) {
      if (!listing) return;
      read.current = wanted;
      setEntries(listing.entries);
      setProblem('');
      return;
    }
    if (read.current === wanted) return;
    let isWanted = true;
    const timer = setTimeout(
      () =>
        api.listFolder(path, showsHidden).then(
          (found) => {
            if (!isWanted) return;
            read.current = wanted;
            setEntries(found.entries);
            setProblem('');
          },
          (cause) => isWanted && setProblem(String(cause)),
        ),
      isAbove ? 0 : PAUSE_MS,
    );
    return () => {
      isWanted = false;
      clearTimeout(timer);
    };
  }, [path, isCurrent, isAbove, listing, turn, showsHidden]);

  // Of the settings only these two have to do with the order.
  const ownSections = useMemo(() => (isGiven || !entries ? [] : arrange(entries, view, settings)), [isGiven, entries, view, settings.foldersFirst, settings.showsOthers]); // eslint-disable-line react-hooks/exhaustive-deps
  const sections = isGiven ? pane.sections : ownSections;
  const order = useMemo(() => (isGiven ? pane.order : sections.flatMap((section) => section.entries)), [isGiven, pane.order, sections]);
  const markedAt = useMemo(() => (marked === null || isCurrent ? -1 : order.findIndex((entry) => isSamePlace(entry.path, marked))), [order, marked, isCurrent]);
  const selection = useMemo(() => (markedAt < 0 ? NOTHING : { ...NOTHING, paths: new Set([order[markedAt].path]) }), [order, markedAt]);
  useEffect(() => {
    if (markedAt >= 0) ownScroller.current?.show(markedAt);
  }, [markedAt]);

  const hands = useMemo<Hands>(
    () => ({
      click: (index) => index !== null && onPick(path, order[index]),
      menu: (index, at) => index !== null && onPick(path, order[index], at),
    }),
    [path, order, onPick],
  );
  const onDrag = useCallback(
    (event: DragEvent<HTMLElement>) => {
      const { name, path: file } = order[Number(event.currentTarget.dataset.index)];
      dragOut(event, name, [file], onProblem);
    },
    [order, onProblem],
  );
  const row = rowHeight(settings);
  const heading = Math.round(30 * textScale(settings));
  const flowOf = useMemo(() => (): Flow => ({ isDown: true, across: 1, width: 0, height: row, heading, gap: 8, edge: 6, side: 6 }), [row, heading]);

  const own: ViewProps = isGiven ? pane : { ...pane, id: `${pane.id}-${path}`, path, sections, order, selection, hands, renaming: null, placeOf: none, onDrag };
  const { label: _label, kept, onKey, children, ...rest } = scrollerOf(own);
  return (
    <section className="pane-column" data-current={isCurrent || undefined}>
      <Scroller
        ref={isCurrent ? scroller : ownScroller}
        {...rest}
        label={path}
        kept={isCurrent ? kept : undefined}
        onKey={isCurrent ? onKey : undefined}
        isReachable={isCurrent}
        flowOf={flowOf}
        renderCell={(index, box) => <SmallRow key={order[index].path} {...cellOf(own, index, box)} />}
      >
        {isCurrent ? (isGiven || !entries ? children : null) : problem ? <p className="pane-column-note">{problem}</p> : entries && !order.length ? <p className="pane-column-note">Nothing in here</p> : null}
      </Scroller>
    </section>
  );
}

/** What is known about a file, at the end of the columns. */
function Facts({ entry, pane }: { entry: Entry; pane: ColumnsViewProps }) {
  const { look, onOpen } = pane;
  const facts: [name: string, value: string][] = [
    ['Kind', kindLabel(entry)],
    ['Size', formatSize(entry.size, look.sizes)],
    ['Changed', formatDate(entry.modified, look.dates)],
    ['Created', formatDate(entry.created ?? 0, look.dates)],
  ];
  return (
    <section className="pane-column pane-facts" aria-label={`About ${entry.name}`}>
      <div className="pane-facts-picture">
        <Picture entry={entry} look={look} />
      </div>
      <h2>{plainName(entry)}</h2>
      <dl>
        {facts.map(
          ([name, value]) =>
            value && (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{value}</dd>
              </div>
            ),
        )}
      </dl>
      <button type="button" className="button" onClick={() => onOpen(entry)}>
        Open
      </button>
    </section>
  );
}

/** A column for each folder on the way, and behind them what is in the selected one. */
export function ColumnsView(props: ColumnsViewProps) {
  const { path, separator, selected, scroller } = props;
  const row = useRef<HTMLDivElement>(null);
  const steps = useMemo(() => stepsOf(path, separator), [path, separator]);
  const only = selected.length === 1 ? selected[0] : null;
  const next = only?.isFolder ? only.path : null;

  // The keys go on in the column that is now the one of the pane.
  useLayoutEffect(() => {
    if (row.current?.contains(document.activeElement)) scroller.current?.focus();
  }, [path, scroller]);
  /** When the pointer was pressed in here, and how far the columns were scrolled then. */
  const pressed = useRef({ at: -Infinity, left: 0 });
  /** Room behind the last column. */
  const spare = useRef<HTMLDivElement>(null);
  // The last ones are in view. After a click that waits: what was clicked has to stay below the pointer for a second one.
  useLayoutEffect(() => {
    const [element, room] = [row.current!, spare.current!];
    const { at, left } = pressed.current;
    const rest = at + DOUBLE_MS - performance.now();
    room.style.width = '0';
    if (rest <= 0) {
      element.scrollLeft = element.scrollWidth;
      return;
    }
    // With fewer columns than before they would all move to the right.
    const width = element.scrollWidth;
    room.style.width = `${Math.max(0, left + element.clientWidth - width)}px`;
    element.scrollLeft = left;
    let timer = setTimeout(() => {
      element.scrollTo({ left: width - element.clientWidth, behavior: isStill() ? 'auto' : 'smooth' });
      timer = setTimeout(() => (room.style.width = '0'), SLIDE_MS);
    }, rest);
    return () => clearTimeout(timer);
  }, [path, only?.path]);

  return (
    <div ref={row} className="pane-columns" onPointerDownCapture={() => (pressed.current = { at: performance.now(), left: row.current!.scrollLeft })}>
      {steps.map((step, i) => (
        <FolderColumn key={step.path} pane={props} path={step.path} marked={steps[i + 1]?.path ?? null} isCurrent={i === steps.length - 1} isAbove={i < steps.length - 1} />
      ))}
      {next !== null && !steps.some((step) => step.path === next) && <FolderColumn key={next} pane={props} path={next} marked={null} isCurrent={false} isAbove={false} />}
      {only && !only.isFolder && <Facts key={only.path} entry={only} pane={props} />}
      {selected.length > 1 && (
        <section className="pane-column pane-facts">
          <p className="pane-column-note">{plural(selected.length, 'item')} selected</p>
        </section>
      )}
      <div ref={spare} className="pane-columns-spare" />
    </div>
  );
}
