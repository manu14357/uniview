import type { DragEvent, KeyboardEvent, MutableRefObject, ReactNode, RefObject } from 'react';
import type { Entry } from '../entry';
import type { ChangeSettings } from '../props';
import type { Section } from '../state/order';
import type { Selection } from '../state/selection';
import type { Settings } from '../state/settings';
import type { FolderSize, ViewState } from '../types';
import type { CellProps, Look } from './cells';
import type { Box } from './layout';
import type { ShowMenu } from './MenuButton';
import type { Naming } from './NameField';
import type { Hands, Place, ScrollerHandle } from './Scroller';

/** What each of the views is given. */
export interface ViewProps {
  /** Of the pane: the ids of its cells begin with it. */
  id: string;
  path: string;
  sections: readonly Section[];
  /** All entries of the sections, one after another. */
  order: readonly Entry[];
  selection: Selection;
  look: Look;
  settings: Settings;
  onSettings: ChangeSettings;
  view: ViewState;
  onView: (change: Partial<ViewState>) => void;
  sizes: ReadonlyMap<string, FolderSize>;
  cut: ReadonlySet<string>;
  dropTarget: string | null;
  /** The path of the one whose name is being changed. */
  renaming: string | null;
  naming: Naming;
  /** The folder of an entry below this one. Empty for all when it is no search. */
  placeOf: (entry: Entry) => string;
  hands: Hands;
  onDrag: (event: DragEvent<HTMLElement>) => void;
  onKey: (event: KeyboardEvent<HTMLElement>) => void;
  scroller: RefObject<ScrollerHandle>;
  kept: MutableRefObject<Place>;
  showMenu: ShowMenu;
  /** In place of files when there are none. */
  children: ReactNode;
}

export const cellId = (pane: string, index: number) => `${pane}-cell-${index}`;

/** What one cell is given. */
export function cellOf(props: ViewProps, index: number, { left, top, width, height }: Box): CellProps {
  const { id, order, selection, look, sizes, cut, dropTarget, renaming, naming, placeOf, onDrag } = props;
  const entry = order[index];
  const { path } = entry;
  return {
    id: cellId(id, index),
    entry,
    index,
    count: order.length,
    left,
    top,
    width,
    height,
    isSelected: selection.paths.has(path),
    isAt: selection.at === path,
    isCut: cut.has(path),
    isTarget: entry.isFolder && dropTarget === path,
    look,
    place: placeOf(entry),
    size: entry.isFolder ? sizes.get(path) : undefined,
    naming: renaming === path ? naming : null,
    onDrag,
  };
}

/** What is the same for the scrolled part of each view. */
export function scrollerOf({ id, path, sections, order, selection, hands, onKey, kept, dropTarget, children }: ViewProps) {
  const at = selection.at === null ? -1 : order.findIndex((entry) => entry.path === selection.at);
  return { label: 'Files', sections, hands, onKey, kept, drop: path, isTarget: dropTarget === path, activeCell: at < 0 ? undefined : cellId(id, at), children };
}
