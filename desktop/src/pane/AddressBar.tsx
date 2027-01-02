import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';
import { api } from '../api';
import { nameOf as lastOf } from '../around/places';
import { BackIcon, FolderIcon, ForwardIcon, HomeIcon, PinIcon, RefreshIcon, UpIcon } from '../icons';
import type { PaneState, Action } from '../types';
import { leftOut, stepsOf, typedPieces } from './crumbs';
import { MenuButton, type ShowMenu } from './MenuButton';

const PAUSE_MS = 90;
const MOST_SUGGESTED = 12;
const MOST_IN_MENU = 15;
/** Around the name of a folder in the path, and the button for those that are left out. */
const AROUND = 32;
const MARK = 40;

interface FieldProps {
  path: string;
  separator: string;
  showsHidden: boolean;
  onGo: (path: string) => void;
  onText: (text: string) => void;
  onEnd: (isByKey: boolean) => void;
}

/** The path as text, with the folders that fit to what is typed. */
function AddressField({ path, separator, showsHidden, onGo, onText, onEnd }: FieldProps) {
  const [typed, setTyped] = useState(path);
  /** The folders in the one that is typed so far. */
  const [known, setKnown] = useState<{ folder: string; paths: { name: string; path: string }[] } | null>(null);
  const [at, setAt] = useState(-1);
  const field = useRef<HTMLInputElement>(null);
  const list = useId();
  const pieces = useMemo(() => (typed === path ? null : typedPieces(typed, separator)), [typed, path, separator]);
  const folder = pieces?.folder ?? null;

  useLayoutEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);
  useEffect(() => {
    if (folder === null) return;
    let isWanted = true;
    const timer = setTimeout(
      () =>
        api.listFolder(folder, showsHidden).then(
          ({ entries }) => isWanted && setKnown({ folder, paths: entries.filter(({ isFolder }) => isFolder).map(({ name, path: own }) => ({ name, path: own })) }),
          () => isWanted && setKnown(null), // what is typed is no folder yet
        ),
      PAUSE_MS,
    );
    return () => {
      isWanted = false;
      clearTimeout(timer);
    };
  }, [folder, showsHidden]);

  const suggested = useMemo(() => {
    if (!pieces || known?.folder !== pieces.folder) return [];
    const begun = pieces.begun.toLowerCase();
    return known.paths.filter(({ name }) => name.toLowerCase().startsWith(begun)).slice(0, MOST_SUGGESTED);
  }, [pieces, known]);
  const change = (text: string) => {
    setTyped(text);
    setAt(-1);
  };
  /** Takes a folder into the field, to go on with what is in it. */
  const take = (taken: string) => {
    change(taken.endsWith(separator) ? taken : taken + separator);
    field.current?.focus();
  };
  const go = (to: string) => {
    onEnd(true);
    if (to) onGo(to);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'Escape') {
      event.stopPropagation();
      onEnd(true);
    } else if (event.key === 'Enter') {
      event.stopPropagation();
      // Only what is typed can start a program, and never a folder that was chosen.
      if (suggested[at]) go(suggested[at].path);
      else {
        onEnd(true);
        if (typed.trim()) onText(typed);
      }
    } else if (event.key === 'Tab' && !event.shiftKey && suggested.length && pieces) take(suggested[Math.max(at, 0)].path);
    else if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && suggested.length) {
      // Once around: between the last and the first one nothing is marked.
      const places = suggested.length + 1;
      setAt(((at + 1 + (event.key === 'ArrowDown' ? 1 : -1) + places) % places) - 1);
    } else return;
    event.preventDefault();
  };
  return (
    <div className="path path-typed pane-path-typed">
      <input
        ref={field}
        value={typed}
        role="combobox"
        aria-label="Path of a folder or file, or a program to start here"
        aria-expanded={suggested.length > 0}
        aria-controls={list}
        aria-autocomplete="list"
        aria-activedescendant={at >= 0 ? `${list}-${at}` : undefined}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => change(event.target.value)}
        onKeyDown={onKeyDown}
        // Another window in front is no reason to end.
        onBlur={() => document.hasFocus() && onEnd(false)}
      />
      {suggested.length > 0 && (
        <div id={list} className="pane-suggestions" role="listbox" aria-label="Folders">
          {suggested.map((one, i) => (
            <div
              key={one.path}
              id={`${list}-${i}`}
              className="pane-suggestion"
              role="option"
              aria-selected={i === at}
              // The field keeps the focus.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => go(one.path)}
            >
              <FolderIcon size={16} />
              <span>{one.name}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

interface CrumbsProps {
  path: string;
  separator: string;
  dropTarget: string | null;
  onGo: (path: string) => void;
  onType: () => void;
  showMenu: ShowMenu;
}

/** The folders above, to go to one of them. In a narrow pane those in the middle are left out. */
function Crumbs({ path, separator, dropTarget, onGo, onType, showMenu }: CrumbsProps) {
  const nav = useRef<HTMLElement>(null);
  const [room, setRoom] = useState(Infinity);
  const [widths, setWidths] = useState<number[]>([]);
  const steps = useMemo(() => stepsOf(path, separator), [path, separator]);
  useLayoutEffect(() => {
    const element = nav.current!;
    const measure = () => setRoom(element.clientWidth - 12);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  useLayoutEffect(() => {
    const context = document.createElement('canvas').getContext('2d');
    if (!context) return;
    const { fontSize, fontFamily } = getComputedStyle(nav.current!);
    context.font = `600 ${fontSize} ${fontFamily}`;
    setWidths(steps.map(({ name }) => Math.ceil(context.measureText(name).width) + AROUND));
  }, [steps]);
  const [from, to] = widths.length === steps.length ? leftOut(widths, room, MARK) : [0, 0];
  const last = steps.length - 1;

  return (
    <nav ref={nav} className="path" aria-label="Folders above" title="Click beside the names to type a path" onClick={(event) => event.target === event.currentTarget && onType()}>
      {steps.map((step, i) => {
        if (i >= from && i < to) {
          if (i > from) return null;
          const hidden = () => steps.slice(from, to).map((one): Action => ({ id: one.path, label: one.name, icon: <FolderIcon size={16} />, run: () => onGo(one.path) }));
          return (
            <span key="left-out" className="step pane-step-more">
              {i > 0 && <span className="step-mark">›</span>}
              <MenuButton label="Folders in between" text="…" className="pane-step-button" actions={hidden} showMenu={showMenu} />
            </span>
          );
        }
        return (
          <span key={step.path} className="step">
            {i > 0 && <span className="step-mark">›</span>}
            <button type="button" aria-current={i === last || undefined} data-drop={step.path} data-target={dropTarget === step.path || undefined} title={step.path} onClick={() => (i === last ? onType() : onGo(step.path))}>
              {step.name}
            </button>
          </span>
        );
      })}
    </nav>
  );
}

interface AddressBarProps extends Omit<CrumbsProps, 'onType'> {
  parent: string | null;
  history: Pick<PaneState, 'back' | 'forward'>;
  showsHidden: boolean;
  isTyping: boolean;
  /** What was typed and ended with Enter. */
  onText: (text: string) => void;
  onTyping: (isTyping: boolean) => void;
  /** The keys are to go to the files again. */
  onLeave: () => void;
  onBack: () => void;
  onForward: () => void;
}

const nameOf = (path: string | null) => (path === null ? 'Home' : lastOf(path));

/** Back, forward and up, and where the pane is. */
export function AddressBar({ path, separator, parent, history, showsHidden, dropTarget, isTyping, onTyping, onLeave, onBack, onForward, onGo, onText, showMenu }: AddressBarProps) {
  /** The places before or after this one, the nearest first. */
  const showTrail = (trail: (string | null)[], step: () => void) => (event: MouseEvent) => {
    event.preventDefault();
    if (!trail.length) return;
    const { left, bottom } = event.currentTarget.getBoundingClientRect();
    const actions = trail
      .slice(-MOST_IN_MENU)
      .reverse()
      .map((place, i): Action => ({
        id: `trail-${i}`,
        label: nameOf(place),
        icon: place === null ? <HomeIcon size={16} /> : <FolderIcon size={16} />,
        run: () => {
          for (let n = 0; n <= i; n++) step();
        },
      }));
    showMenu({ x: left, y: bottom + 4 }, actions);
  };
  return (
    <>
      <div className="bar-group">
        <button type="button" className="tool" title="Back (Alt+←), right click for all" aria-label="Back" disabled={!history.back.length} onClick={onBack} onContextMenu={showTrail(history.back, onBack)}>
          <BackIcon />
        </button>
        <button type="button" className="tool" title="Forward (Alt+→), right click for all" aria-label="Forward" disabled={!history.forward.length} onClick={onForward} onContextMenu={showTrail(history.forward, onForward)}>
          <ForwardIcon />
        </button>
        <button type="button" className="tool" title="Folder above (Alt+↑)" aria-label="Folder above" disabled={!parent} data-drop={parent ?? undefined} data-target={(parent !== null && dropTarget === parent) || undefined} onClick={() => parent && onGo(parent)}>
          <UpIcon />
        </button>
      </div>
      {isTyping ? (
        <AddressField
          path={path}
          separator={separator}
          showsHidden={showsHidden}
          onGo={onGo}
          onText={onText}
          onEnd={(isByKey) => {
            onTyping(false);
            if (isByKey) onLeave();
          }}
        />
      ) : (
        <Crumbs path={path} separator={separator} dropTarget={dropTarget} onGo={onGo} onType={() => onTyping(true)} showMenu={showMenu} />
      )}
    </>
  );
}

/** What stands at the end of the bar. */
export function FolderTools({ isPinned, onPin, onRefresh }: { isPinned: boolean; onPin: () => void; onRefresh: () => void }) {
  return (
    <div className="bar-group">
      <button type="button" className="tool" aria-pressed={isPinned} title={isPinned ? 'Unpin this folder' : 'Pin this folder to the sidebar'} aria-label="Pin this folder" onClick={onPin}>
        <PinIcon />
      </button>
      <button type="button" className="tool" title="Look again (F5)" aria-label="Look again" onClick={onRefresh}>
        <RefreshIcon />
      </button>
    </div>
  );
}
