import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';
import { flushSync } from 'react-dom';
import { api } from '../api';
import { Modal } from '../around/Modal';
import type { Entry } from '../entry';
import { plainName } from '../icon/kind';
import { SearchIcon } from '../icons';
import { folderOf } from '../paths';
import { parseSearch } from '../state/filter';
import { formatDate, formatSize } from '../state/formats';
import { shownKeys } from '../state/keys';
import { Badge } from '../Tile';
import type { Point } from '../types';
import { useRows } from '../useRows';
import { findApi } from './api';
import { useFind } from './useFind';
import { marked, sumOf } from './words';
import './find.css';

export interface FindEverywhereProps {
  onOpen: (entry: Entry) => void;
  /** Shows it in its folder. */
  onShow: (entry: Entry) => void;
  /** Comes after `onClose`: a menu cannot lie over this. Without it there is no menu. */
  onMenu?: (at: Point, entry: Entry) => void;
  onClose: () => void;
  onProblem: (cause: unknown) => void;
  /** What the field is for, in place of files alone. */
  label?: string;
  /** Puts more to what was found, or in another order. */
  arrange?: (text: string, found: readonly Entry[]) => Entry[];
  /** How something is named, if not by its file and its folder. */
  inWords?: (entry: Entry) => { name?: string; place?: string };
  /** Something to say that has nothing to do with what is typed. */
  note?: string;
}

const NOTHING: readonly Entry[] = [];
const AS_IT_IS: NonNullable<FindEverywhereProps['inWords']> = () => ({});

/** As high as `.find-row` is in find.css. */
const ROW = 48;
const PAGE = 8;
const SHOW_KEYS = shownKeys('Ctrl+Enter', navigator.userAgent.includes('Mac'));

/** What was looked for last is there again the next time, and goes with the first key. */
let lastText = '';

interface RowProps {
  entry: Entry;
  place: number;
  count: number;
  words: string;
  isActive: boolean;
  inWords: NonNullable<FindEverywhereProps['inWords']>;
  onPoint: (place: number) => void;
  onChoose: (place: number, isShown: boolean) => void;
  onMenu: (place: number, at: Point) => void;
}

const Row = memo(function Row({ entry, place, count, words, isActive, inWords, onPoint, onChoose, onMenu }: RowProps) {
  const { name = plainName(entry), place: where } = inWords(entry);
  const [about, setAbout] = useState(entry);
  useEffect(() => {
    setAbout(entry);
    if (entry.modified) return;
    // The disk was too slow for all of them at once.
    let isCurrent = true;
    api.fileEntry(entry.path).then(
      (read) => isCurrent && setAbout(read),
      () => undefined,
    );
    return () => {
      isCurrent = false;
    };
  }, [entry]);
  return (
    <div
      id={`find-${place}`}
      className="find-row"
      role="option"
      aria-selected={isActive}
      aria-setsize={count}
      aria-posinset={place + 1}
      data-hidden={entry.isHidden || undefined}
      title={entry.path}
      // The list also moves below a pointer that rests.
      onPointerMove={(event) => (event.movementX !== 0 || event.movementY !== 0) && onPoint(place)}
      // The field keeps the focus.
      onMouseDown={(event) => event.preventDefault()}
      onClick={(event) => onChoose(place, event.ctrlKey || event.metaKey)}
      onContextMenu={(event) => {
        event.preventDefault();
        event.stopPropagation();
        onMenu(place, { x: event.clientX, y: event.clientY });
      }}
    >
      <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
      <span className="find-names">
        <span className="find-name">{marked(name, words).map(({ text, isFound }, at) => (isFound ? <mark key={at}>{text}</mark> : <span key={at}>{text}</span>))}</span>
        <span className="find-folder">{where ?? folderOf(entry)}</span>
      </span>
      {/* Of a program only its entry in a menu is known. */}
      {where === undefined && (
        <span className="find-about">
          <span>{about.modified && !about.isFolder ? formatSize(about.size) : ''}</span>
          <span>{formatDate(about.modified)}</span>
        </span>
      )}
    </div>
  );
});

/** A field over the window that finds every file on the disks of this computer by its name. */
export function FindEverywhere({ onOpen, onShow, onMenu, onClose, onProblem, label = 'Find a file on this computer', arrange, inWords = AS_IT_IS, note }: FindEverywhereProps) {
  const [text, setText] = useState(lastText);
  /** By its path: the list can change while it is looked at. Empty for the first one. */
  const [chosen, setChosen] = useState('');
  const field = useRef<HTMLInputElement>(null);
  /** Enter was pressed while it still looks: whether the folder is wanted. */
  const early = useRef<boolean | null>(null);
  const { found, isSearching, problem, state } = useFind(text);
  const all = found?.entries ?? NOTHING;
  const entries = useMemo(() => (arrange ? arrange(text, all) : all), [arrange, text, all]);
  const { ref, onScroll, from, to, offset, total, show } = useRows(entries.length, { width: 0, height: ROW });
  const at = Math.min(Math.max(entries.findIndex(({ path }) => path === chosen), 0), entries.length - 1);
  const isOff = state?.isOn === false;
  const { words } = parseSearch(text);

  useLayoutEffect(() => field.current?.select(), []);
  useLayoutEffect(() => {
    if (at >= 0) show(at);
  }, [at, show]);

  /** First this is gone: what is done now may take the focus. */
  const leave = (then: () => void) => {
    flushSync(onClose);
    then();
  };
  const choose = (place: number, isShown: boolean) => {
    const entry = entries[place];
    if (!entry) return;
    leave(() => {
      if (isShown) onShow(entry);
      else if (entry.modified) onOpen(entry);
      // Nobody has looked at it yet, and it opens by what it is now.
      else api.fileEntry(entry.path).then(onOpen, onProblem);
    });
  };
  const openMenu = (place: number, point: Point) => {
    const entry = entries[place];
    if (entry && onMenu) leave(() => onMenu(point, entry));
  };
  // The rows are only drawn again when something in them changes.
  const latest = useRef({ choose, openMenu, entries, at });
  useLayoutEffect(() => {
    latest.current = { choose, openMenu, entries, at };
  });
  const [forRows] = useState(() => ({
    onPoint: (place: number) => setChosen(latest.current.entries[place]?.path ?? ''),
    onChoose: (place: number, isShown: boolean) => latest.current.choose(place, isShown),
    onMenu: (place: number, point: Point) => latest.current.openMenu(place, point),
  }));

  const go = (place: number) => setChosen(entries[place]?.path ?? '');
  const onKeyDown = (event: KeyboardEvent) => {
    const last = entries.length - 1;
    if (event.key === 'ArrowDown') go(at >= last ? 0 : at + 1);
    else if (event.key === 'ArrowUp') go(at <= 0 ? last : at - 1);
    else if (event.key === 'PageDown') go(Math.min(at + PAGE, last));
    else if (event.key === 'PageUp') go(Math.max(at - PAGE, 0));
    // Alt+Enter is for the properties, which are not here.
    else if (event.key === 'Enter' && !event.altKey && !event.nativeEvent.isComposing) {
      const isShown = event.ctrlKey || event.metaKey;
      // What is opened must be what was typed.
      if (isSearching) early.current = isShown;
      else choose(at, isShown);
    } else return;
    event.preventDefault();
  };
  // Enter came before the answer to the last letters.
  useEffect(() => {
    if (isSearching || early.current === null) return;
    const isShown = early.current;
    early.current = null;
    const timer = setTimeout(() => latest.current.choose(latest.current.at, isShown));
    return () => clearTimeout(timer);
  }, [isSearching]);
  /** The key for menus, which the browser tells as a click into the field. */
  const onFieldMenu = (event: MouseEvent<HTMLInputElement>) => {
    const row = event.button === 2 || at < 0 ? null : document.getElementById(`find-${at}`)?.getBoundingClientRect();
    if (!row) return;
    event.preventDefault();
    event.stopPropagation();
    openMenu(at, { x: row.left + 40, y: row.bottom - 8 });
  };
  const turnOn = () => {
    field.current?.focus();
    findApi.set(true).catch(onProblem);
  };

  const sum = sumOf(found, state);
  return (
    <Modal className="palette find" label="Find files on this computer" onCancel={onClose} closesOutside>
      <div className="palette-inner">
        <div className="palette-field">
          <SearchIcon />
          <input
            ref={field}
            data-first
            type="text"
            role="combobox"
            aria-expanded={entries.length > 0}
            aria-controls="find-list"
            aria-activedescendant={at >= from && at < to ? `find-${at}` : undefined}
            aria-label={label}
            placeholder={label}
            spellCheck={false}
            autoComplete="off"
            value={text}
            onChange={(event) => {
              lastText = event.target.value;
              setText(event.target.value);
              setChosen('');
              early.current = null;
              if (ref.current) ref.current.scrollTop = 0;
            }}
            onKeyDown={onKeyDown}
            onContextMenu={onFieldMenu}
          />
        </div>
        <div ref={ref} id="find-list" className="find-list" role="listbox" aria-label="Files" onScroll={onScroll} hidden={!entries.length}>
          <div role="presentation" style={{ height: total }}>
            <div role="presentation" style={{ transform: `translateY(${offset}px)` }}>
              {entries.slice(from, to).map((entry, row) => (
                <Row key={entry.path} entry={entry} place={from + row} count={entries.length} words={words} isActive={from + row === at} inWords={inWords} {...forRows} />
              ))}
            </div>
          </div>
        </div>
        {isOff && (
          <div className="palette-nothing">
            <p>The list of all file names is turned off.</p>
            <button type="button" className="button" onClick={turnOn}>
              Turn it on
            </button>
          </div>
        )}
        {note && (
          <p className="palette-nothing" role="alert">
            {note}
          </p>
        )}
        {problem && <p className="palette-nothing">{problem}</p>}
        {found && !entries.length && !problem && (
          <p className="palette-nothing">{found.isReady ? 'Nothing is called that. Try fewer letters.' : 'Nothing is called that so far. The names of your files are still being read.'}</p>
        )}
        {sum && (
          <div className="find-foot">
            <span role="status">{sum}</span>
            {entries.length > 0 && (
              <span className="find-keys" aria-hidden="true">
                <kbd>Enter</kbd> opens <kbd>{SHOW_KEYS}</kbd> shows the folder
              </span>
            )}
          </div>
        )}
      </div>
    </Modal>
  );
}
