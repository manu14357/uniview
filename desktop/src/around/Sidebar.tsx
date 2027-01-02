import { useRef, useState, type ButtonHTMLAttributes, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { plainName } from '../icon/kind';
import { CloseIcon, ForwardIcon, HomeIcon, OpenIcon, PinIcon, SettingsIcon } from '../icons';
import type { SidebarProps } from '../props';
import { DEFAULTS } from '../state/settings';
import { Badge } from '../Tile';
import type { Drive } from '../types';
import { PlaceIcon, RoomBar, roomText } from './PlaceIcon';
import { PlusIcon } from './icons';
import { nameOf, openers } from './places';
import './around.css';

const MOST_RECENT = 6;
const LEAST_WIDTH = 160;
const MOST_WIDTH = 480;
/** Nearer to where it began it is a click. */
const DRAG_FROM = 5;

const within = (width: number) => Math.round(Math.min(Math.max(width, LEAST_WIDTH), MOST_WIDTH));

/** One place of a list moved to another. */
export function moved<T>(list: readonly T[], from: number, to: number): T[] {
  const rest = [...list];
  rest.splice(to, 0, ...rest.splice(from, 1));
  return rest;
}

interface PinnedProps extends Pick<SidebarProps, 'pinned' | 'onPinned' | 'onGo'> {
  /** What every row for a folder has: its place, and whether it is marked. */
  markOf: (path: string) => ButtonHTMLAttributes<HTMLButtonElement>;
}

/** The pinned folders. Dragged up or down they get another order; the line shows where one would go. */
function Pinned({ pinned, onPinned, onGo, markOf }: PinnedProps) {
  const list = useRef<HTMLUListElement>(null);
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const start = useRef<{ at: number; y: number } | null>(null);
  const wasDragged = useRef(false);

  /** Before which of them the pointer is, as the place it would then have. */
  const placeAt = (y: number, from: number) => {
    const rows = [...(list.current?.children ?? [])].map((row) => row.getBoundingClientRect());
    const before = rows.filter(({ top, height }) => y > top + height / 2).length;
    return before > from ? before - 1 : before;
  };
  const onPointerMove = (event: PointerEvent<HTMLElement>) => {
    // It may have been let go elsewhere.
    if (event.buttons === 0) start.current = null;
    const from = start.current;
    if (!from || (!drag && Math.abs(event.clientY - from.y) < DRAG_FROM)) return;
    if (!drag) {
      event.currentTarget.setPointerCapture(event.pointerId);
      wasDragged.current = true;
    }
    setDrag({ from: from.at, to: placeAt(event.clientY, from.at) });
  };
  const end = (isDropped: boolean) => {
    start.current = null;
    if (!drag) return;
    setDrag(null);
    if (isDropped && drag.from !== drag.to) onPinned(moved(pinned, drag.from, drag.to));
  };
  const onKeyDown = (event: KeyboardEvent, at: number) => {
    const by = event.key === 'ArrowUp' ? -1 : event.key === 'ArrowDown' ? 1 : 0;
    if (!by || !(event.ctrlKey || event.metaKey) || !event.shiftKey) return;
    event.preventDefault();
    if (pinned[at + by] !== undefined) onPinned(moved(pinned, at, at + by));
  };
  /** The line is at the row that the moved one would push away. */
  const lineOf = (at: number) => {
    if (!drag || drag.from === drag.to || at !== drag.to) return undefined;
    return drag.to < drag.from ? 'above' : 'below';
  };
  return (
    <ul ref={list}>
      {pinned.map((folder, at) => {
        const opens = openers(folder, onGo);
        return (
          <li key={folder} className="place-pinned" data-line={lineOf(at)} data-moving={drag?.from === at || undefined}>
            <button
              type="button"
              className="place"
              {...markOf(folder)}
              {...opens}
              aria-keyshortcuts="Control+Shift+ArrowUp Control+Shift+ArrowDown"
              onPointerDown={(event) => {
                wasDragged.current = false;
                if (event.button === 0) start.current = { at, y: event.clientY };
              }}
              onPointerMove={onPointerMove}
              onPointerUp={() => end(true)}
              onPointerCancel={() => end(false)}
              onKeyDown={(event) => onKeyDown(event, at)}
              onClick={(event) => {
                // The end of a drag is no click.
                if (!wasDragged.current) opens.onClick(event);
                wasDragged.current = false;
              }}
            >
              <PinIcon />
              <span>{nameOf(folder)}</span>
            </button>
            <button type="button" className="place-remove" title="Unpin" aria-label={`Unpin ${nameOf(folder)}`} onClick={() => onPinned(pinned.filter((other) => other !== folder))}>
              <CloseIcon size={13} />
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** The edge that changes the width. Kept when it is let go. */
function Edge({ width, onWidth, onEnd }: { width: number; onWidth: (width: number | null) => void; onEnd: (width: number) => void }) {
  const start = useRef<{ x: number; width: number } | null>(null);
  const wanted = (x: number) => within(start.current!.width + x - start.current!.x);
  return (
    <div
      className="sidebar-edge"
      role="separator"
      aria-orientation="vertical"
      aria-label="Width of the sidebar"
      aria-valuemin={LEAST_WIDTH}
      aria-valuemax={MOST_WIDTH}
      aria-valuenow={width}
      tabIndex={0}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        start.current = { x: event.clientX, width };
      }}
      onPointerMove={(event) => start.current && onWidth(wanted(event.clientX))}
      onPointerUp={(event) => {
        if (!start.current) return;
        const next = wanted(event.clientX);
        const isChanged = next !== start.current.width;
        start.current = null;
        onWidth(null);
        if (isChanged) onEnd(next);
      }}
      onPointerCancel={() => {
        start.current = null;
        onWidth(null);
      }}
      onDoubleClick={() => onEnd(DEFAULTS.sidebarWidth)}
      onKeyDown={(event) => {
        const by = event.key === 'ArrowLeft' ? -16 : event.key === 'ArrowRight' ? 16 : 0;
        if (!by || event.altKey || event.ctrlKey || event.metaKey) return;
        event.preventDefault();
        onEnd(within(width + by));
      }}
    />
  );
}

export function Sidebar({ places, drives, pinned, recent, path, isHome, settings, onSettings, dropTarget, onHome, onGo, onPinned, onRecent, onOpenFiles, onShowSettings, onMenu, more, groups, servers }: SidebarProps) {
  const [dragged, setDragged] = useState<number | null>(null);
  const width = dragged ?? settings.sidebarWidth;
  const own = places.filter(({ kind }) => !/^(disk|removable|network)$/.test(kind));

  const markOf = (to: string) => ({
    'aria-current': !isHome && path === to ? ('page' as const) : undefined,
    'data-drop': to,
    'data-dropping': dropTarget === to || undefined,
    title: to,
    onContextMenu: (event: { preventDefault: () => void; clientX: number; clientY: number }) => {
      event.preventDefault();
      onMenu({ x: event.clientX, y: event.clientY }, to);
    },
  });
  const section = (key: string, label: string, content: ReactNode, tool?: ReactNode) => {
    const isClosed = settings.closedSections.includes(key);
    const toggle = () => onSettings({ closedSections: isClosed ? settings.closedSections.filter((other) => other !== key) : [...settings.closedSections, key] });
    return (
      <section>
        <h2 className={`sidebar-head${tool ? ' sidebar-head-more' : ''}`}>
          <button type="button" aria-expanded={!isClosed} onClick={toggle}>
            <ForwardIcon size={11} /> {label}
          </button>
          {tool}
        </h2>
        {!isClosed && content}
      </section>
    );
  };
  const driveRow = (drive: Drive) => (
    <li key={drive.path}>
      <button type="button" className="place sidebar-drive" {...markOf(drive.path)} title={[drive.path, roomText(drive)].filter(Boolean).join(' · ')} {...openers(drive.path, onGo)}>
        <PlaceIcon kind={drive.kind} />
        <span className="sidebar-drive-about">
          <span>{drive.name}</span>
          <RoomBar drive={drive} />
        </span>
      </button>
    </li>
  );
  return (
    <nav data-part="sidebar" className="sidebar sidebar-wide" aria-label="Places" style={{ width }}>
      <button type="button" className="button button-main sidebar-open" title="Open files" onClick={onOpenFiles}>
        <OpenIcon size={16} /> Open files
      </button>
      <div className="sidebar-scroll">
        <ul>
          <li>
            <button type="button" className="place" aria-current={isHome ? 'page' : undefined} onClick={onHome}>
              <HomeIcon />
              <span>Home</span>
            </button>
          </li>
        </ul>
        {pinned.length > 0 && section('pinned', 'Pinned', <Pinned pinned={pinned} onPinned={onPinned} onGo={onGo} markOf={markOf} />)}
        {groups && section('groups', 'Tab groups', groups)}
        {own.length > 0 &&
          section(
            'places',
            'Places',
            <ul>
              {own.map(({ name, path: to, kind }) => (
                <li key={to}>
                  <button type="button" className="place" {...markOf(to)} {...openers(to, onGo)}>
                    <PlaceIcon kind={kind} />
                    <span>{name}</span>
                  </button>
                </li>
              ))}
            </ul>,
          )}
        {drives.length > 0 && section('drives', 'Drives', <ul>{drives.map(driveRow)}</ul>)}
        {servers &&
          section(
            'servers',
            'Servers',
            servers.list,
            <button type="button" className="tool" title="Add a server" aria-label="Add a server" onClick={servers.onAdd}>
              <PlusIcon size={14} />
            </button>,
          )}
        {more && section('tags', 'Tags', more)}
        {recent.length > 0 &&
          section(
            'recent',
            'Recent',
            <ul>
              {recent.slice(0, MOST_RECENT).map((entry) => (
                <li key={entry.path}>
                  <button type="button" className="place place-file" title={entry.path} onClick={() => onRecent(entry)}>
                    <Badge name={entry.name} isFolder={false} of={entry} />
                    <span>{plainName(entry)}</span>
                  </button>
                </li>
              ))}
            </ul>,
          )}
      </div>
      <button type="button" className="place sidebar-settings" title="Settings" onClick={onShowSettings}>
        <SettingsIcon />
        <span>Settings</span>
      </button>
      <Edge width={width} onWidth={setDragged} onEnd={(next) => onSettings({ sidebarWidth: next })} />
    </nav>
  );
}
