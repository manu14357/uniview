import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { flushSync } from 'react-dom';
import { pickActions } from '../actions';
import { CheckIcon, ForwardIcon } from '../icons';
import type { MenuProps } from '../props';
import type { Action, Point } from '../types';
import './around.css';

/** Between a menu and the edge of the window. */
const EDGE = 6;
/** A pointer on its way passes other rows, which are not meant. */
const OPEN_MS = 130;
const CLOSE_MS = 280;
const TYPING_MS = 700;

/** Beside a row of the menu before, or at a point. */
type Anchor = Point | DOMRect;

function placeFor(anchor: Anchor, width: number, height: number): { left: number; top: number } {
  const isRow = anchor instanceof DOMRect;
  const right = isRow ? anchor.right - 3 : anchor.x;
  const left = isRow ? anchor.left - width + 3 : anchor.x - width;
  const top = isRow ? anchor.top - 6 : anchor.y;
  const fitsRight = right + width <= innerWidth - EDGE;
  return {
    left: Math.max(EDGE, fitsRight ? right : left >= EDGE ? left : innerWidth - EDGE - width),
    top: Math.max(EDGE, Math.min(top, innerHeight - EDGE - height)),
  };
}

interface LevelProps {
  actions: readonly Action[];
  anchor: Anchor;
  label: string;
  /** Opened with the keyboard: its first row is marked. */
  startsInside: boolean;
  onChoose: (action: Action) => void;
  /** Goes back to the menu before this one; the first one closes. */
  onBack: () => void;
  isFirst: boolean;
  onEnter?: () => void;
}

function Level({ actions, anchor, label, startsInside, onChoose, onBack, isFirst, onEnter }: LevelProps) {
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  /** The row whose submenu is open, by its id: the rows before it may become others. */
  const [opened, setOpened] = useState<{ id: string; anchor: DOMRect; byKeys: boolean } | null>(null);
  const openedAt = opened ? actions.findIndex(({ id }) => id === opened.id) : -1;
  const open = opened && openedAt >= 0 ? { at: openedAt, anchor: opened.anchor, byKeys: opened.byKeys } : null;
  const setOpen = (next: { at: number; anchor: DOMRect; byKeys: boolean } | null) => setOpened(next && { id: actions[next.at].id, anchor: next.anchor, byKeys: next.byKeys });
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const typed = useRef({ text: '', time: 0 });
  /** The row below the pointer, which is only meant again once it was left. */
  const pointed = useRef(-1);
  const hasIcons = actions.some(({ icon, isOn }) => icon || isOn !== undefined);

  const rows = () => [...(box.current?.querySelectorAll<HTMLButtonElement>(':scope > .menu-item') ?? [])];
  const focusRow = (at: number) => rows()[at]?.focus();

  useLayoutEffect(() => {
    const { offsetWidth, offsetHeight } = box.current!;
    setPlace(placeFor(anchor, offsetWidth, offsetHeight));
  }, [anchor, actions]);
  useLayoutEffect(() => {
    const first = startsInside ? box.current?.querySelector<HTMLElement>('.menu-item:not([aria-disabled])') : null;
    if (isFirst || startsInside) (first ?? box.current)?.focus({ preventScroll: true });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- only when it opens
  useEffect(() => () => clearTimeout(timer.current), []);

  const openRow = (at: number, byKeys: boolean) => {
    clearTimeout(timer.current);
    const row = rows()[at];
    if (row && actions[at].more && !actions[at].isOff) setOpen({ at, anchor: row.getBoundingClientRect(), byKeys });
  };
  const point = (at: number) => {
    if (pointed.current === at) return;
    pointed.current = at;
    rows()[at]?.focus({ preventScroll: true });
    clearTimeout(timer.current);
    if (open?.at === at) return;
    if (actions[at].more && !actions[at].isOff) timer.current = setTimeout(() => openRow(at, false), open ? CLOSE_MS : OPEN_MS);
    else if (open) timer.current = setTimeout(() => setOpen(null), CLOSE_MS);
  };
  const choose = (at: number, byKeys: boolean) => {
    const action = actions[at];
    if (!action || action.isOff) return;
    if (action.more) openRow(at, byKeys);
    else onChoose(action);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    event.stopPropagation();
    pointed.current = -1;
    clearTimeout(timer.current);
    const all = rows();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    /** The next row that can be used, around the end. */
    const step = (from: number, by: number) => {
      for (let n = 1; n <= actions.length; n++) {
        const next = (from + by * n + actions.length * (n + 1)) % actions.length;
        if (!actions[next].isOff) {
          setOpen(null);
          return focusRow(next);
        }
      }
    };
    if (event.key === 'ArrowDown') step(at, 1);
    else if (event.key === 'ArrowUp') step(at < 0 ? 0 : at, -1);
    else if (event.key === 'Home') step(-1, 1);
    else if (event.key === 'End') step(0, -1);
    else if (event.key === 'ArrowRight') {
      if (actions[at]?.more) openRow(at, true);
    } else if (event.key === 'ArrowLeft') {
      if (!isFirst) onBack();
    } else if (event.key === 'Enter' || event.key === ' ') choose(at, true);
    else if (event.key === 'Escape' || event.key === 'Tab') onBack();
    else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const isGoingOn = event.timeStamp - typed.current.time < TYPING_MS;
      const text = (isGoingOn ? typed.current.text : '') + event.key.toLowerCase();
      typed.current = { text, time: event.timeStamp };
      // The same letter again goes to the next row that begins with it.
      const isSame = [...text].every((letter) => letter === text[0]);
      const wanted = isSame ? text[0] : text;
      for (let n = isSame ? 1 : 0; n <= actions.length; n++) {
        const next = (Math.max(at, isSame ? -1 : 0) + n) % actions.length;
        if (actions[next] && !actions[next].isOff && actions[next].label.toLowerCase().startsWith(wanted)) {
          focusRow(next);
          break;
        }
      }
    } else return;
    event.preventDefault();
  };

  return (
    <>
      <div
        ref={box}
        className="menu-level"
        role="menu"
        aria-label={label}
        tabIndex={-1}
        style={place ?? { left: 0, top: 0, opacity: 0 }}
        onKeyDown={onKeyDown}
        onPointerEnter={onEnter}
        onContextMenu={(event) => event.preventDefault()}
      >
        {actions.map((action, at) => (
          <Fragment key={action.id}>
            {action.startsGroup && at > 0 && <div className="menu-line" role="separator" />}
            <button
              type="button"
              className="menu-item"
              role={action.isOn === undefined ? 'menuitem' : 'menuitemcheckbox'}
              aria-checked={action.isOn}
              aria-disabled={action.isOff || undefined}
              aria-haspopup={action.more ? 'menu' : undefined}
              aria-expanded={action.more ? open?.at === at : undefined}
              data-danger={action.isDanger || undefined}
              tabIndex={-1}
              onPointerMove={(event) => event.pointerType !== 'touch' && point(at)}
              onClick={() => choose(at, false)}
            >
              {hasIcons && <span className="menu-icon">{action.isOn ? <CheckIcon size={16} /> : action.icon}</span>}
              <span className="menu-label">{action.label}</span>
              {action.keys && <span className="menu-keys">{action.keys}</span>}
              {action.more && (
                <span className="menu-more">
                  <ForwardIcon size={14} />
                </span>
              )}
            </button>
          </Fragment>
        ))}
      </div>
      {open && actions[open.at]?.more && (
        <Level
          key={actions[open.at].id}
          actions={actions[open.at].more!}
          anchor={open.anchor}
          label={actions[open.at].label}
          startsInside={open.byKeys}
          onChoose={onChoose}
          onBack={() => {
            const { at } = open;
            setOpen(null);
            focusRow(at);
          }}
          isFirst={false}
          onEnter={() => {
            clearTimeout(timer.current);
            pointed.current = -1;
          }}
        />
      )}
    </>
  );
}

/** The rows that a menu opened with, as they are now. One that is gone stays in its place, turned off. */
export const steady = (first: readonly Action[], all: readonly Action[]): Action[] => first.map((was) => all.find(({ id }) => id === was.id) ?? { ...was, isOff: true });

interface SteadyMenuProps {
  at: MenuProps['at'];
  /** All commands as they are right now. */
  all: readonly Action[];
  /** Those that the menu is for. */
  ids: readonly string[];
  onClose: () => void;
}

/** A menu of commands. They may turn on and off while it is open, but no row comes or goes: a click must not meet another one than it was meant for. */
export function SteadyMenu({ at, all, ids, onClose }: SteadyMenuProps) {
  const [first] = useState(() => pickActions(all, ids));
  return <Menu at={at} actions={steady(first, all)} onClose={onClose} />;
}

/** All that can be done with something, at the pointer. */
export function Menu({ at, actions, onClose }: MenuProps) {
  const close = useRef(onClose);
  close.current = onClose;
  // Asked before its rows are in the page and take the focus.
  const [before] = useState(() => document.activeElement);

  useLayoutEffect(
    () => () => {
      const now = document.activeElement;
      if (before instanceof HTMLElement && (now === null || now === document.body || now.closest('.menu-level'))) before.focus({ preventScroll: true });
    },
    [before],
  );

  useEffect(() => {
    const end = () => close.current();
    const endOutside = (event: Event) => {
      if (!(event.target instanceof Element && event.target.closest('.menu-level'))) end();
    };
    window.addEventListener('pointerdown', endOutside, true);
    window.addEventListener('wheel', endOutside, { capture: true, passive: true });
    window.addEventListener('blur', end);
    window.addEventListener('resize', end);
    return () => {
      window.removeEventListener('pointerdown', endOutside, true);
      window.removeEventListener('wheel', endOutside, true);
      window.removeEventListener('blur', end);
      window.removeEventListener('resize', end);
    };
  }, []);

  const choose = useCallback((action: Action) => {
    // First gone, and the focus back: what is done now may take it.
    flushSync(() => close.current());
    action.run();
  }, []);

  return <Level key={`${at.x} ${at.y}`} actions={actions} anchor={at} label="Commands" startsInside={false} onChoose={choose} onBack={() => close.current()} isFirst />;
}
