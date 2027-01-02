import type { DragEvent } from 'react';
import type { Entry } from '../entry';
import { isPale, plainName } from '../icon/kind';
import { kindOf } from '../kinds';
import { formatDate, formatSize } from '../state/formats';
import { endingAt } from '../state/names';
import type { Column, Settings } from '../state/settings';
import { TagDots } from '../tags/TagDots';
import { Badge, Tile } from '../Tile';
import type { FolderSize } from '../types';
import { LinkIcon } from './icons';
import { NameField, type Naming } from './NameField';

/** The settings that change how an entry looks. The same object until one of them changes, so that rows need not be drawn again. */
export interface Look extends Pick<Settings, 'showsExtensions' | 'dates' | 'sizes' | 'columns' | 'hasThumbnails' | 'opensByClick'> {
  theme: 'light' | 'dark';
}

/** What each row and card is given. Nothing in it changes while the files are scrolled. */
export interface CellProps {
  id: string;
  entry: Entry;
  index: number;
  count: number;
  left: number;
  top: number;
  width: number;
  height: number;
  isSelected: boolean;
  /** The keys go on from here. */
  isAt: boolean;
  isCut: boolean;
  /** What is dragged would go into it. */
  isTarget: boolean;
  look: Look;
  /** The folder that it is in, for what a search found. */
  place: string;
  size?: FolderSize;
  /** While its name is being changed. */
  naming: Naming | null;
  onDrag: (event: DragEvent<HTMLElement>) => void;
}

/** What is the same for a row and a card. */
export function attributesOf({ id, entry, index, count, left, top, width, height, isSelected, isAt, isCut, isTarget, naming, onDrag }: CellProps) {
  return {
    id,
    role: 'option',
    'aria-selected': isSelected,
    'aria-setsize': count,
    'aria-posinset': index + 1,
    title: naming ? undefined : entry.path,
    'data-index': index,
    'data-at': isAt || undefined,
    'data-odd': index % 2 === 1 || undefined,
    'data-cut': isCut || undefined,
    'data-hidden': entry.isHidden || undefined,
    'data-dim': isPale(entry) || undefined,
    'data-naming': naming !== null || undefined,
    'data-drop': entry.isFolder ? entry.path : undefined,
    'data-target': isTarget || undefined,
    // All of a selected one can be dragged. On another one the room around its name begins a box.
    draggable: isSelected && !naming,
    onDragStart: onDrag,
    style: width ? { left, top, width, height } : { left, right: left, top, height },
  } as const;
}

export function shownName(entry: Entry, showsExtensions: boolean): string {
  const name = plainName(entry);
  // What is before the ending of a shortcut is all name, also with a dot in it.
  return showsExtensions || name !== entry.name ? name : name.slice(0, endingAt(name, entry.isFolder));
}

/** The name with the tags behind it, or the field that changes it. */
export function Name({ entry, look, naming, className }: { entry: Entry; look: Look; naming: Naming | null; className: string }) {
  if (naming) return <NameField entry={entry} naming={naming} />;
  return (
    <>
      <span className={`${className} pane-name`}>
        {entry.isLink && (
          <span className="pane-link" role="img" aria-label="Link">
            <LinkIcon size={12} />
          </span>
        )}
        {shownName(entry, look.showsExtensions)}
      </span>
      <TagDots path={entry.path} />
    </>
  );
}

/** Its picture, or only its kind when the user wants no pictures. */
export function Picture({ entry, look }: { entry: Entry; look: Look }) {
  if (look.hasThumbnails) return <Tile entry={entry} theme={look.theme} />;
  return (
    <span className="tile tile-kind">
      <Badge name={entry.name} isFolder={entry.isFolder} size="large" of={entry} />
    </span>
  );
}

export const kindLabel = ({ name, isFolder }: Entry) => (isFolder ? 'Folder' : kindOf(name).label);

/** What a column says about an entry. */
export function textOf(column: Column, entry: Entry, look: Look, size?: FolderSize): string {
  if (column === 'modified') return formatDate(entry.modified, look.dates);
  if (column === 'created') return formatDate(entry.created ?? 0, look.dates);
  if (column === 'kind') return kindLabel(entry);
  if (!entry.isFolder) return formatSize(entry.size, look.sizes);
  return size ? formatSize(size.size, look.sizes) + (size.isDone ? '' : '…') : '';
}
