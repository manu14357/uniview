import { useEffect, useRef, useState, type DragEvent, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { dragOut } from '../drag';
import { CloseIcon, FolderIcon, HomeIcon, SidebarIcon } from '../icons';
import { shownKeys } from '../state/keys';
import { Badge } from '../Tile';
import type { Point, Tab } from '../types';
import { PlusIcon } from './icons';
import { nameOf } from './places';
import './around.css';

export interface TabStripProps {
  tabs: readonly Tab[];
  /** The id of the one that is shown. */
  active: number;
  isMac: boolean;
  hasSidebar: boolean;
  closesByMiddleClick: boolean;
  dropTarget: string | null;
  onSidebar: () => void;
  onShow: (id: number) => void;
  onClose: (id: number) => void;
  onNew: () => void;
  /** `to`: its place when it is there. */
  onMove: (id: number, to: number) => void;
  onMenu: (at: Point, id: number) => void;
  /** A tab was let go outside of the window. */
  onOut: (id: number) => void;
  onProblem: (cause: unknown) => void;
  /** At the end of the strip. */
  more?: ReactNode;
}

/** Nearer to where it began it is a click. */
const DRAG_FROM = 6;
/** So far below the strip, a file is on its way out of the window. */
const OUT_FROM = 24;
/** So near to an end, the strip moves along. */
const EDGE = 30;

/** A name for a tab, and its paths in full. */
export function textsOf(tab: Tab): { name: string; title: string } {
  if (tab.kind === 'file') return { name: tab.entry.name, title: tab.entry.path };
  const paths = tab.panes.map(({ path }) => path);
  return { name: paths.map((path) => (path === null ? 'Home' : nameOf(path))).join(' | '), title: paths.map((path) => path ?? 'Home').join(' | ') };
}

interface Drag {
  id: number;
  from: number;
  to: number;
  /** How far the tab is from its place, and how wide it is. */
  by: number;
  width: number;
}

/** What is known when the pointer goes down: the tabs stay where they are in the page until it is let go. */
interface Start {
  id: number;
  at: number;
  x: number;
  scroll: number;
  /** The middle and the width of each tab. */
  middles: number[];
  width: number;
}

export function TabStrip({ tabs, active, isMac, hasSidebar, closesByMiddleClick, dropTarget, onSidebar, onShow, onClose, onNew, onMove, onMenu, onOut, onProblem, more }: TabStripProps) {
  const list = useRef<HTMLDivElement>(null);
  const start = useRef<Start | null>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const keys = (shortcut: string) => shownKeys(shortcut, isMac);

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [active, tabs.length]);

  const onPointerDown = (event: PointerEvent<HTMLElement>, tab: Tab, at: number) => {
    if (event.button !== 0 || (event.target as Element).closest('button')) return;
    // The tab hears of the pointer also where that is not above it any more.
    event.currentTarget.setPointerCapture(event.pointerId);
    if (tab.id !== active) onShow(tab.id);
    const rects = [...(list.current?.querySelectorAll('[role="tab"]') ?? [])].map((element) => element.getBoundingClientRect());
    start.current = { id: tab.id, at, x: event.clientX, scroll: list.current?.scrollLeft ?? 0, middles: rects.map(({ left, width }) => left + width / 2), width: rects[at]?.width ?? 0 };
  };
  const onPointerMove = (event: PointerEvent<HTMLElement>, tab: Tab) => {
    const from = start.current;
    const strip = list.current;
    if (!from || !strip || from.id !== tab.id) return;
    const box = strip.getBoundingClientRect();
    if (tab.kind === 'file' && event.clientY > box.bottom + OUT_FROM) {
      // The system goes on with it, and this window hears no end of it.
      start.current = null;
      setDrag(null);
      if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
      dragOut(event as unknown as DragEvent<HTMLElement>, tab.entry.name, [tab.entry.path], onProblem);
      return;
    }
    if (!drag && Math.abs(event.clientX - from.x) < DRAG_FROM) return;
    if (event.clientX < box.left + EDGE) strip.scrollLeft -= 8;
    else if (event.clientX > box.right - EDGE) strip.scrollLeft += 8;
    const by = event.clientX - from.x + strip.scrollLeft - from.scroll;
    const middle = from.middles[from.at] + by;
    const pinned = tabs.filter(({ isPinned }) => isPinned).length;
    const before = from.middles.filter((other, at) => at !== from.at && other < middle).length;
    // Pinned ones stay before the others.
    const to = tab.isPinned ? Math.min(before, pinned - 1) : Math.max(before, pinned);
    setDrag({ id: tab.id, from: from.at, to, by, width: from.width });
  };
  const end = (isDropped: boolean) => {
    start.current = null;
    if (!drag) return;
    setDrag(null);
    if (isDropped && drag.to !== drag.from) onMove(drag.id, drag.to);
  };
  /** The dragged tab is at the pointer, and the others make room for it. */
  const shiftOf = (id: number, at: number) => {
    if (!drag) return undefined;
    if (drag.id === id) return `translateX(${drag.by}px)`;
    if (at > drag.from && at <= drag.to) return `translateX(${-drag.width}px)`;
    return at < drag.from && at >= drag.to ? `translateX(${drag.width}px)` : undefined;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>, tab: Tab, at: number) => {
    if (event.target !== event.currentTarget || event.ctrlKey || event.metaKey || event.altKey) return;
    const focus = (to: number) => list.current?.querySelectorAll<HTMLElement>('[role="tab"]')[(to + tabs.length) % tabs.length]?.focus();
    if (event.key === 'Enter' || event.key === ' ') onShow(tab.id);
    else if (event.key === 'ArrowRight') focus(at + 1);
    else if (event.key === 'ArrowLeft') focus(at - 1);
    else if (event.key === 'Home') focus(0);
    else if (event.key === 'End') focus(-1);
    else return;
    event.preventDefault();
  };

  return (
    <header className="tabstrip" data-part="tabs">
      <button type="button" className="tool" aria-pressed={hasSidebar} title={`Sidebar (${keys('Ctrl+B')})`} aria-label="Sidebar" onClick={onSidebar}>
        <SidebarIcon />
      </button>
      <div
        ref={list}
        className="tabstrip-list"
        role="tablist"
        aria-label="Open folders and files"
        data-dragging={drag ? true : undefined}
        onWheel={(event) => {
          if (event.deltaY && !event.shiftKey) event.currentTarget.scrollLeft += event.deltaY;
        }}
      >
        {tabs.map((tab, at) => {
          const { name, title } = textsOf(tab);
          const path = tab.kind === 'folder' ? tab.panes[tab.active].path : null;
          return (
            <div
              key={tab.id}
              className="tabstrip-tab"
              role="tab"
              tabIndex={tab.id === active ? 0 : -1}
              aria-selected={tab.id === active}
              aria-label={tab.isPinned ? `${name}, pinned` : name}
              title={title}
              data-pinned={tab.isPinned || undefined}
              data-moving={drag?.id === tab.id || undefined}
              data-drop={path ?? undefined}
              data-dropping={(path !== null && dropTarget === path) || undefined}
              style={{ transform: shiftOf(tab.id, at) }}
              onPointerDown={(event) => onPointerDown(event, tab, at)}
              onPointerMove={(event) => onPointerMove(event, tab)}
              onPointerUp={({ clientX, clientY }) => {
                const isOut = clientX < 0 || clientY < 0 || clientX > innerWidth || clientY > innerHeight;
                const isDragged = start.current !== null && (drag !== null || isOut);
                end(!isOut);
                if (isOut && isDragged) onOut(tab.id);
              }}
              onPointerCancel={() => end(false)}
              // For those who do not use a pointer: that shows it when it goes down.
              onClick={() => tab.id !== active && onShow(tab.id)}
              onKeyDown={(event) => onKeyDown(event, tab, at)}
              onMouseDown={(event) => event.button === 1 && event.preventDefault()}
              onAuxClick={(event) => event.button === 1 && closesByMiddleClick && !tab.isPinned && onClose(tab.id)}
              onContextMenu={(event) => {
                event.preventDefault();
                onMenu({ x: event.clientX, y: event.clientY }, tab.id);
              }}
            >
              {tab.kind === 'file' ? <Badge name={tab.entry.name} isFolder={false} /> : path === null ? <HomeIcon size={16} /> : <FolderIcon size={16} />}
              {!tab.isPinned && (
                <>
                  <span className="tabstrip-name">{name}</span>
                  <button
                    type="button"
                    className="tabstrip-close"
                    tabIndex={-1}
                    title={`Close (${keys('Ctrl+W')})`}
                    aria-label={`Close ${name}`}
                    onClick={(event) => {
                      event.stopPropagation();
                      onClose(tab.id);
                    }}
                  >
                    <CloseIcon size={14} />
                  </button>
                </>
              )}
            </div>
          );
        })}
      </div>
      <button type="button" className="tool tabstrip-new" title={`New tab (${keys('Ctrl+T')})`} aria-label="New tab" onClick={onNew}>
        <PlusIcon size={17} />
      </button>
      <div className="tabstrip-space" onDoubleClick={onNew} />
      {more}
    </header>
  );
}
