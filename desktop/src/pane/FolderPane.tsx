import { forwardRef, useCallback, useContext, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type KeyboardEvent, type MouseEvent } from 'react';
import { api } from '../api';
import { Menu } from '../around/Menu';
import { dragOut } from '../drag';
import type { Entry } from '../entry';
import { mayBePackage } from '../icon/follow';
import { canShow, type Group } from '../kinds';
import type { FolderPaneHandle, FolderPaneProps } from '../props';
import { canSearchBelow } from '../remote/address';
import { parseSearch, tagged } from '../state/filter';
import { TagsContext } from '../tags';
import { isTyping as isTypingIn } from '../state/keys';
import { arrange, thenOf } from '../state/order';
import { NOTHING, select, selectAll, selectBox, selectOthers, selectSameKind, stillThere, type Selection } from '../state/selection';
import { useFolder } from '../state/useFolder';
import { useSearch } from '../state/useSearch';
import { useSizes } from '../state/useSizes';
import type { Action, Listing, Point, ViewState } from '../types';
import { AddressBar, FolderTools } from './AddressBar';
import type { Look } from './cells';
import { ColumnsView } from './ColumnsView';
import { CommandBar, ViewTools } from './CommandBar';
import { childToward, isSamePlace } from './crumbs';
import { DetailsView } from './DetailsView';
import { GridView } from './GridView';
import { groupOf, KindChips } from './KindChips';
import { findByLetters } from './letters';
import { ListView } from './ListView';
import { menuHasClosed } from './MenuButton';
import { arrangeWall, isOnWall } from './months';
import type { Naming } from './NameField';
import { Nothing } from './Nothing';
import { PhotosView } from './PhotosView';
import type { Hands, Place, ScrollerHandle } from './Scroller';
import { SearchBox } from './SearchBox';
import { fits, isEnough } from './searchWords';
import { StatusBar } from './StatusBar';
import type { ViewProps } from './views';
import './pane.css';

/** Letters that follow each other so quickly are the beginning of one name. */
const TYPING_MS = 800;
const MOST_PLACES = 200;
const NONE: Entry[] = [];
const TOP: Place = { left: 0, top: 0 };

/** Where each pane was scrolled to in the folders it has shown, and where its keys were. */
const places = new Map<string, Place & { at: string | null }>();
/** What each pane was to select, once it is selected or the user chose something else: a tab that is shown again does not do it twice. */
const settled = new Map<string, readonly string[]>();

/** What is to be selected in the folder that the pane goes to. */
interface Wish {
  path: string;
  /** `null` for the first one. */
  select: string | null;
  menuAt?: Point;
}

/** What is done once the files of a folder are there. */
interface Arrival {
  place: Place | null;
  select: string | null;
  isFirst: boolean;
  /** It is brought into view. Otherwise the place is enough. */
  isShown: boolean;
  menuAt?: Point;
}

const MOVES = new Set(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown']);

const isSameList = (a: readonly Entry[], b: readonly Entry[]) => a === b || (a.length === b.length && a.every((entry, i) => entry === b[i]));
const isKnown = ({ isFolder, name }: Entry) => isFolder || canShow(name);

/** A folder: where it is, what can be done with it, and its files in one of five views. */
export const FolderPane = forwardRef<FolderPaneHandle, FolderPaneProps>(function FolderPane(props, ref) {
  const { id, path, separator, theme, settings, onSettings, onView, history, onBack, onForward, onGo, onAddress, isActive, onActive, isPinned, onPin, wanted, renaming, cut, actions, onProblem, dropTarget } = props;
  const [words, setWords] = useState('');
  const [group, setGroup] = useState<Group | null>(null);
  /** With those that are gone or left out: `selection` is without them. */
  const [chosen, setChosen] = useState<Selection>(NOTHING);
  const [isAddressTyped, setIsAddressTyped] = useState(false);
  /** The next name to change after one was saved with Tab. */
  const [nextRenaming, setNextRenaming] = useState<string | null>(null);
  /** Folders whose size was asked for here. */
  const [asked, setAsked] = useState<string[]>([]);
  const [ownTurn, setOwnTurn] = useState(0);
  const [menu, setMenu] = useState<{ at: Point; actions: readonly Action[] } | null>(null);
  const [shownPath, setShownPath] = useState(path);
  /** Turns with each folder, so that the files of the next one arrive anew. */
  const [isOdd, setIsOdd] = useState(false);
  // Another folder starts without the search and the selection in the one before, from its first picture on.
  if (shownPath !== path) {
    setShownPath(path);
    setIsOdd((now) => !now);
    setWords('');
    setGroup(null);
    setChosen(NOTHING);
    setIsAddressTyped(false);
    setNextRenaming(null);
    setAsked([]);
  }

  const scroller = useRef<ScrollerHandle>(null);
  const searchField = useRef<HTMLInputElement>(null);
  const kept = useRef<Place>(TOP);
  const turn = props.turn + ownTurn;
  const editing = nextRenaming ?? renaming;

  const { listing, problem, isLoading } = useFolder(id, path, settings, turn);
  const { sizes, measure: measureSizes, stop: stopSizes } = useSizes();
  const query = useMemo(() => (words.trim() ? parseSearch(words) : null), [words]);
  const isSearch = settings.searchesBelow && canSearchBelow(path) && query !== null && isEnough(query);
  const search = useSearch(path, isSearch ? query : null, settings, turn);
  // Until the folders below have answered, what fits in this one is there at once.
  const found = isSearch ? search.found : null;

  const { view: viewKind, sort, isReversed, group: grouping, gridSize } = props.view;
  const second = thenOf(props.view);
  const [thenSort, isThenReversed] = [second?.sort, second?.isReversed ?? false];
  // The same object as long as nothing in it changes: with another one all files would be put in order again.
  const view = useMemo<ViewState>(() => ({ view: viewKind, sort, isReversed, then: thenSort && { sort: thenSort, isReversed: isThenReversed }, group: grouping, gridSize }), [viewKind, sort, isReversed, thenSort, isThenReversed, grouping, gridSize]);
  // The columns are folders, and what a search finds comes from many.
  const shownKind = found && viewKind === 'columns' ? 'details' : viewKind;

  const entries = (found ?? listing)?.entries ?? NONE;
  const { showsOthers } = settings;
  const possible = useMemo(() => (showsOthers || shownKind === 'photos' ? entries.length : entries.filter(isKnown).length), [entries, showsOthers, shownKind]);
  const { tags, of } = useContext(TagsContext);
  const matching = useMemo(() => tagged(found || !query ? entries : entries.filter(fits(query)), query?.tags, of, tags), [entries, found, query, of, tags]);
  // The wall has its own rule for what is on it, and says itself what is not.
  const isWall = shownKind === 'photos';
  const visible = useMemo(() => (showsOthers || isWall ? matching : matching.filter(isKnown)), [matching, showsOthers, isWall]);
  const showable = useMemo(() => (isWall ? visible.filter(isOnWall) : visible), [visible, isWall]);
  const shown = useMemo(() => (group ? showable.filter((entry) => !entry.isFolder && groupOf(entry) === group) : showable), [showable, group]);
  const sortingSizes = sort === 'size' || thenSort === 'size' || grouping === 'size' ? sizes : undefined;
  // Of the settings only these two have to do with the order.
  const sections = useMemo(() => (isWall ? arrangeWall : arrange)(shown, view, settings, sortingSizes), [shown, isWall, view, settings.foldersFirst, showsOthers, sortingSizes]); // eslint-disable-line react-hooks/exhaustive-deps
  const order = useMemo(() => (sections.length === 1 ? sections[0].entries : sections.flatMap((section) => section.entries)), [sections]);
  const selection = useMemo(() => stillThere(chosen, order), [chosen, order]);
  const selected = useMemo(() => (selection.paths.size ? order.filter((entry) => selection.paths.has(entry.path)) : NONE), [order, selection]);
  const others = matching.length - visible.length;

  // What is done later reads from here, so that it can stay the same function and no row is drawn again for it.
  const now = useRef({ props, listing, found, order, selection, selected, shownKind });
  now.current = { props, listing, found, order, selection, selected, shownKind };

  // ── Selecting ────────────────────────────────────────────────────────────

  const choose = useCallback((next: Selection) => {
    settled.set(now.current.props.id, now.current.props.wanted);
    setChosen(next);
  }, []);
  const chooseAt = useCallback(
    (index: number, how: 'only' | 'toggle' | 'range' = 'only') => {
      const { order: all, selection: before } = now.current;
      const entry = all[index] as Entry | undefined;
      if (entry) choose(select(before, entry.path, how, all));
    },
    [choose],
  );
  /** The number of the entry that the keys go on from, or -1. */
  const placeOfKeys = useCallback(() => {
    const { order: all, selection: before } = now.current;
    return before.at === null ? -1 : all.findIndex((entry) => entry.path === before.at);
  }, []);

  /** While a box is drawn nobody else is told: the preview would open each file that it passes. */
  const isBanding = useRef(false);
  const reported = useRef<{ selected: Entry[]; listing: Listing | null } | null>(null);
  useEffect(() => {
    if (isBanding.current) return;
    const before = reported.current;
    if (before && before.listing === listing && isSameList(before.selected, selected)) return;
    reported.current = { selected, listing };
    now.current.props.onSelection(selected, listing);
  }, [selected, listing]);

  // ── Opening and going ────────────────────────────────────────────────────

  const open = useCallback((opened: Entry[], where?: 'tab' | 'pane') => {
    const { props: given, order: all } = now.current;
    if (!opened.length) return;
    if (!where && opened.length === 1 && opened[0].isFolder && !mayBePackage(opened[0])) given.onGo(opened[0].path);
    else given.onOpen(opened, all.filter(({ isFolder, name }) => !isFolder && canShow(name)), where);
  }, []);
  const openOne = useCallback((entry: Entry) => open([entry]), [open]);

  const wish = useRef<Wish | null>(null);
  /** For a file in another column than that of the pane. */
  const pick = useCallback(
    (folder: string, entry: Entry, menuAt?: Point) => {
      const { props: given, order: all } = now.current;
      if (!isSamePlace(folder, given.path)) {
        wish.current = { path: folder, select: entry.path, menuAt };
        given.onGo(folder);
        return;
      }
      chooseAt(all.findIndex((one) => one.path === entry.path));
      if (menuAt) given.onMenu(menuAt, entry);
    },
    [chooseAt],
  );

  /** The keys go to the files when they would go nowhere. */
  const refocus = useCallback(() => {
    requestAnimationFrame(() => {
      if (now.current.props.isActive && document.activeElement === document.body) scroller.current?.focus();
    });
  }, []);

  const arrival = useRef<Arrival | null>(null);
  const gone = useRef<{ path: string; forward: number } | null>(null);
  const lastAt = useRef<string | null>(null);
  useLayoutEffect(() => {
    const { props: given, shownKind: kind } = now.current;
    const { forward } = given.history;
    const before = gone.current;
    gone.current = { path, forward: forward.length };
    const key = `${id} ${path}`;
    const old = places.get(key);
    // One step back makes the way forward longer by one, and one step forward shorter by one.
    const isReturn = !before || forward.length > before.forward || (before.forward > 0 && forward.length === before.forward - 1);
    const wished = wish.current && isSamePlace(wish.current.path, path) ? wish.current : null;
    wish.current = null;
    // From a folder to one above it: the way down again is selected.
    const child = before && before.path !== path ? childToward(path, before.path, given.separator) : null;
    arrival.current = {
      // A column stays where it is when the next one is used.
      place: kind === 'columns' ? null : isReturn && old ? old : TOP,
      select: wished ? wished.select : (child ?? (isReturn && old ? old.at : null)),
      isFirst: wished !== null && wished.select === null,
      isShown: wished !== null || child !== null,
      menuAt: wished?.menuAt,
    };
    kept.current = TOP;
    if (kind !== 'columns') scroller.current?.goTo(TOP);
    if (given.isActive && !isTypingIn(document.activeElement)) scroller.current?.focus();
    return () => {
      places.delete(key);
      places.set(key, { ...kept.current, at: lastAt.current });
      if (places.size > MOST_PLACES) places.delete(places.keys().next().value!);
    };
  }, [id, path]);
  // It is the one of the folder before until the effect above has kept it.
  useLayoutEffect(() => {
    lastAt.current = selection.at;
  }, [selection.at, path]);
  useLayoutEffect(() => {
    const arrived = arrival.current;
    if (!arrived || !listing) return;
    arrival.current = null;
    if (arrived.place) scroller.current?.goTo(arrived.place);
    const { select: sought, isFirst, isShown, menuAt } = arrived;
    const index = isFirst ? 0 : sought === null ? -1 : order.findIndex((entry) => isSamePlace(entry.path, sought));
    const entry = order[index] as Entry | undefined;
    if (!entry) return;
    setChosen(select(NOTHING, entry.path, 'only', order));
    if (isShown) scroller.current?.show(index);
    if (menuAt) now.current.props.onMenu(menuAt, entry);
  }, [listing, order, path]);

  // In another view the same file is in the picture.
  useLayoutEffect(() => {
    const index = placeOfKeys();
    if (index >= 0) {
      kept.current = TOP;
      scroller.current?.show(index);
    }
    refocus();
  }, [shownKind, gridSize, placeOfKeys, refocus]);

  // What was made, pasted or renamed.
  useLayoutEffect(() => {
    if (!wanted.length || settled.get(id) === wanted || !listing) return;
    // The next name is being changed already.
    if (nextRenaming !== null && order.some((entry) => entry.path === nextRenaming)) {
      settled.set(id, wanted);
      return;
    }
    const paths = new Set(wanted);
    const there = order.filter((entry) => paths.has(entry.path)).map((entry) => entry.path);
    if (!there.length) return;
    // The others may still be on their way.
    if (there.length === paths.size) settled.set(id, wanted);
    setChosen({ paths: new Set(there), anchor: there[0], at: there[0] });
    scroller.current?.show(order.findIndex((entry) => entry.path === there[0]));
  }, [id, wanted, order, listing, nextRenaming]);

  // ── Names ────────────────────────────────────────────────────────────────

  useLayoutEffect(() => {
    const index = editing === null ? -1 : now.current.order.findIndex((entry) => entry.path === editing);
    if (index >= 0) scroller.current?.show(index);
  }, [editing]);
  const naming = useMemo<Naming>(
    () => ({
      // What a search found is in other folders, and the names there are not known here.
      taken: () => (now.current.found ? [] : (now.current.listing?.entries.map(({ name }) => name) ?? [])),
      onSave: (entry, name, goesOn) => {
        const { props: given, order: all } = now.current;
        const at = all.findIndex((one) => one.path === entry.path);
        const next = (goesOn && at >= 0 ? all[at + 1] : undefined) as Entry | undefined;
        if (next) chooseAt(at + 1);
        setNextRenaming(next?.path ?? null);
        if (name !== entry.name) given.onRename(entry, name);
        given.onRenameEnd();
        if (!next) refocus();
      },
      onEnd: () => {
        setNextRenaming(null);
        now.current.props.onRenameEnd();
        refocus();
      },
    }),
    [chooseAt, refocus],
  );

  // ── Pointer ──────────────────────────────────────────────────────────────

  const beforeBand = useRef<Selection>(NOTHING);
  const hands = useMemo<Hands>(
    () => ({
      press: (index, event) => {
        if (event.ctrlKey || event.metaKey || event.shiftKey) return;
        // At once, so that a drag takes it along. One of several selected stays with the others until it is let go.
        if (!now.current.selection.paths.has(now.current.order[index].path)) chooseAt(index);
      },
      click: (index, event) => {
        const isAdding = event.ctrlKey || event.metaKey;
        if (index === null) {
          if (!isAdding && !event.shiftKey) choose(NOTHING);
          return;
        }
        chooseAt(index, event.shiftKey ? 'range' : isAdding ? 'toggle' : 'only');
        if (now.current.props.settings.opensByClick && !isAdding && !event.shiftKey && event.detail < 2) open([now.current.order[index]]);
      },
      open: (index) => {
        if (!now.current.props.settings.opensByClick) open([now.current.order[index]]);
      },
      openBeside: (index) => open([now.current.order[index]], 'tab'),
      menu: (index, at, isByKey) => {
        const { props: given, order: all, selection: before } = now.current;
        const place = isByKey ? placeOfKeys() : (index ?? -1);
        const entry = all[place] as Entry | undefined;
        if (!entry) {
          choose(NOTHING);
          given.onMenu(isByKey ? (scroller.current?.pointOn(0) ?? at) : at, null);
          return;
        }
        if (!before.paths.has(entry.path)) chooseAt(place);
        if (isByKey) scroller.current?.show(place);
        given.onMenu(isByKey ? (scroller.current?.pointOn(place) ?? at) : at, entry);
      },
      bandStart: () => {
        isBanding.current = true;
        beforeBand.current = now.current.selection;
      },
      band: (cells, isAdding) => {
        const all = now.current.order;
        // Files may have gone since the last picture.
        const touched = cells.filter((index) => index < all.length).map((index) => all[index].path);
        choose(selectBox(beforeBand.current, touched, isAdding));
      },
      bandEnd: () => {
        isBanding.current = false;
        // Another object, and then it is told.
        setChosen((done) => ({ ...done }));
      },
    }),
    [choose, chooseAt, open, placeOfKeys],
  );
  const onDrag = useCallback((event: DragEvent<HTMLElement>) => {
    const { order: all, selection: before, selected: together, props: given } = now.current;
    const entry = all[Number(event.currentTarget.dataset.index)] as Entry | undefined;
    if (!entry) return event.preventDefault();
    const dragged = before.paths.has(entry.path) ? together : [entry];
    dragOut(
      event,
      dragged.length > 1 ? `${dragged.length.toLocaleString('en-US')} items` : entry.name,
      dragged.map((one) => one.path),
      given.onProblem,
    );
  }, []);

  // ── Keys ─────────────────────────────────────────────────────────────────

  const letters = useRef({ text: '', time: -Infinity });
  const onKey = useCallback(
    (event: KeyboardEvent<HTMLElement>) => {
      if (event.defaultPrevented || event.nativeEvent.isComposing || isTypingIn(event.target)) return;
      const { key, shiftKey, altKey, ctrlKey, metaKey } = event;
      if (altKey) return;
      const { order: all, selection: before, selected: together, listing: current, props: given } = now.current;
      const at = placeOfKeys();

      if (key === 'Enter') {
        // A button among the files has its own use for it.
        if (shiftKey || !together.length || event.target !== event.currentTarget) return;
        event.preventDefault();
        open(together, ctrlKey || metaKey ? 'tab' : undefined);
        return;
      }
      if (key === ' ' && ctrlKey && !shiftKey && !metaKey) {
        if (at < 0) return;
        event.preventDefault();
        chooseAt(at, 'toggle');
        return;
      }
      if (MOVES.has(key)) {
        if (metaKey || (ctrlKey && key.startsWith('Page'))) return;
        if (now.current.shownKind === 'columns' && (key === 'ArrowLeft' || key === 'ArrowRight')) {
          if (ctrlKey || shiftKey) return;
          event.preventDefault();
          if (key === 'ArrowLeft') {
            if (current?.parent) given.onGo(current.parent);
          } else if (at >= 0 && all[at].isFolder) {
            wish.current = { path: all[at].path, select: null };
            given.onGo(all[at].path);
          }
          return;
        }
        const next = at < 0 ? (key === 'End' ? all.length - 1 : 0) : (scroller.current?.step(at, key) ?? null);
        if (next === null || next < 0 || next >= all.length) return;
        event.preventDefault();
        // With Ctrl only the place moves, to select more with Ctrl and Space.
        if (ctrlKey && !shiftKey) choose({ ...before, at: all[next].path });
        else chooseAt(next, shiftKey ? 'range' : 'only');
        scroller.current?.show(next);
        return;
      }
      if (key.length !== 1 || key === ' ' || ctrlKey || metaKey) return;
      event.preventDefault();
      const text = (event.timeStamp - letters.current.time < TYPING_MS ? letters.current.text : '') + key;
      letters.current = { text, time: event.timeStamp };
      const next = findByLetters(all, at, text);
      if (next < 0) return;
      chooseAt(next);
      scroller.current?.show(next);
    },
    [choose, chooseAt, open, placeOfKeys],
  );

  // ── Sizes of folders ─────────────────────────────────────────────────────

  const measure = useCallback(() => {
    const { selected: some, order: all } = now.current;
    const folders = (some.some(({ isFolder }) => isFolder) ? some : all).filter(({ isFolder }) => isFolder).map((entry) => entry.path);
    if (!folders.length) return;
    setAsked(folders);
    measureSizes(folders);
  }, [measureSizes]);
  // What is counted for a folder that nobody looks at only keeps the drive busy.
  useEffect(() => stopSizes, [path, stopSizes]);
  const showsSizes = sort === 'size' || thenSort === 'size' || grouping === 'size' || viewKind === 'grid' || (viewKind === 'details' && settings.columns.includes('size'));
  const isCounting = settings.countsFolders && showsSizes;
  const listed = listing && !listing.isArchive ? listing.entries : NONE;
  useEffect(() => {
    if (!isCounting) return;
    // A link may lead anywhere, also back to where it is.
    const folders = listed.filter(({ isFolder, isLink }) => isFolder && !isLink).map((entry) => entry.path);
    if (!folders.length) return;
    let isCurrent = true;
    api.safety([path]).then(
      ({ isNetwork }) => {
        if (!isCurrent || isNetwork) return;
        setAsked(folders);
        measureSizes(folders);
      },
      () => undefined, // then nothing is counted
    );
    return () => {
      isCurrent = false;
    };
  }, [isCounting, listed, path, measureSizes]);
  const counted = useMemo(() => asked.filter((one) => sizes.get(one)?.isDone).length, [asked, sizes]);

  // ── What the window asks for ─────────────────────────────────────────────

  useImperativeHandle(
    ref,
    (): FolderPaneHandle => ({
      seen: () => ({ selected: now.current.selected, listing: now.current.listing }),
      focus: () => scroller.current?.focus(),
      select: (which) => {
        const { order: all, selection: before } = now.current;
        if (which === 'all') choose({ ...selectAll(all), at: before.at ?? all.at(0)?.path ?? null });
        else if (which === 'none') choose({ ...NOTHING, at: before.at });
        else choose(which === 'others' ? selectOthers(before, all) : selectSameKind(before, all));
      },
      search: () => {
        searchField.current?.focus();
        searchField.current?.select();
      },
      typeAddress: () => setIsAddressTyped(true),
      measure,
    }),
    [choose, measure],
  );

  const showMenu = useCallback((at: Point, given: readonly Action[]) => setMenu({ at, actions: given }), []);
  const closeMenu = useCallback(() => {
    menuHasClosed();
    setMenu(null);
    refocus();
  }, [refocus]);
  const again = () => setOwnTurn((count) => count + 1);
  const leaveSearch = (isToFirst: boolean) => {
    scroller.current?.focus();
    if (!isToFirst || selection.paths.size || !order.length) return;
    chooseAt(0);
    scroller.current?.show(0);
  };

  const placeOf = useCallback((entry: Entry) => (found ? entry.path.slice(path.length, -entry.name.length).replace(/^[\\/]+|[\\/]+$/g, '') : ''), [found, path]);
  const { showsExtensions, dates, sizes: sizeStyle, columns, hasThumbnails, opensByClick } = settings;
  const look = useMemo<Look>(() => ({ showsExtensions, dates, sizes: sizeStyle, columns, hasThumbnails, opensByClick, theme }), [showsExtensions, dates, sizeStyle, columns, hasThumbnails, opensByClick, theme]);

  const files: ViewProps = {
    id,
    path,
    sections,
    order,
    selection,
    look,
    settings,
    onSettings,
    view,
    onView,
    sizes,
    cut,
    dropTarget,
    renaming: editing,
    naming,
    placeOf,
    hands,
    onDrag,
    onKey,
    scroller,
    kept,
    showMenu,
    children: !order.length && (
      <Nothing
        problem={problem || search.problem}
        isWaiting={listing === null ? isLoading : isSearch && search.isSearching}
        isReady={listing !== null}
        isSearch={isSearch && !problem}
        isFiltered={words.trim() !== '' || group !== null}
        others={others}
        showsHidden={settings.showsHidden}
        onSettings={onSettings}
        onAgain={again}
        onClear={() => {
          setWords('');
          setGroup(null);
        }}
      />
    ),
  };

  return (
    <div className="browser pane" data-active={isActive || undefined} data-pane={id} data-opens={opensByClick ? 'click' : undefined} onPointerDownCapture={() => isActive || onActive()} onFocusCapture={() => isActive || onActive()}>
      {/* The keys stay with the files when a button is clicked. */}
      <div className="pane-top" onMouseDown={(event: MouseEvent) => event.target instanceof Element && event.target.closest('button') && event.preventDefault()}>
        <div className="bar pane-bar">
          <AddressBar
            path={path}
            separator={separator}
            parent={listing?.parent ?? null}
            history={history}
            showsHidden={settings.showsHidden}
            dropTarget={dropTarget}
            isTyping={isAddressTyped}
            onTyping={setIsAddressTyped}
            onLeave={() => scroller.current?.focus()}
            onBack={onBack}
            onForward={onForward}
            onGo={onGo}
            onText={onAddress}
            showMenu={showMenu}
          />
          <SearchBox field={searchField} words={words} onWords={setWords} isBelow={settings.searchesBelow} onBelow={(searchesBelow) => onSettings({ searchesBelow })} onLeave={leaveSearch} showMenu={showMenu} />
          <FolderTools isPinned={isPinned} onPin={onPin} onRefresh={again} />
        </div>
        {settings.hasCommandBar && <CommandBar actions={actions} view={view} onView={onView} showMenu={showMenu} />}
        <div className="filters pane-filters">
          <KindChips entries={showable} group={group} onGroup={setGroup} />
          {!settings.hasCommandBar && (
            <>
              <span className="filters-space" />
              <ViewTools view={view} onView={onView} showMenu={showMenu} />
            </>
          )}
        </div>
      </div>
      <div className="files pane-files" data-turn={isOdd ? 'odd' : 'even'}>
        {shownKind === 'details' && <DetailsView {...files} />}
        {shownKind === 'grid' && <GridView {...files} />}
        {shownKind === 'photos' && <PhotosView {...files} leftOut={visible.length - showable.length} isBare={!showable.length} />}
        {shownKind === 'list' && <ListView {...files} />}
        {shownKind === 'columns' && <ColumnsView {...files} separator={separator} listing={listing} turn={turn} selected={selected} onPick={pick} onOpen={openOne} onProblem={onProblem} />}
      </div>
      {settings.hasStatusBar && (
        <StatusBar
          settings={settings}
          onSettings={onSettings}
          shown={order.length}
          all={possible}
          selected={selected}
          sizes={sizes}
          others={others}
          listing={listing}
          found={found}
          isSearching={isSearch && search.isSearching}
          searchProblem={order.length ? search.problem : ''}
          isLoading={isLoading}
          counting={counted < asked.length ? { done: counted, all: asked.length } : null}
          onStopCounting={() => {
            setAsked([]);
            stopSizes();
          }}
        />
      )}
      {menu && <Menu at={menu.at} actions={menu.actions} onClose={closeMenu} />}
    </div>
  );
});
