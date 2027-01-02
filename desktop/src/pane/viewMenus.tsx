import type { ReactNode } from 'react';
import { GridIcon, ListIcon } from '../icons';
import { thenOf } from '../state/order';
import type { Action, GroupKey, SortKey, View, ViewState } from '../types';
import { LABELS } from './columns';
import { GRID_SIZES } from './GridView';
import { ColumnsIcon, DetailsIcon, GroupIcon, SortIcon, WallIcon } from './icons';

type ChangeView = (change: Partial<ViewState>) => void;

export const VIEWS: [view: View, label: string, icon: ReactNode][] = [
  ['details', 'Details', <DetailsIcon key="details" />],
  ['list', 'List', <ListIcon key="list" />],
  ['grid', 'Pictures', <GridIcon key="grid" />],
  ['columns', 'Columns', <ColumnsIcon key="columns" />],
  ['photos', 'Photos', <WallIcon key="photos" />],
];

const nothing = () => undefined;
const SORTS: SortKey[] = ['name', 'modified', 'created', 'kind', 'size'];
const GROUPINGS: [group: GroupKey, label: string][] = [
  ['none', 'No groups'],
  ['kind', 'Kind'],
  ['modified', 'Changed'],
  ['size', 'Size'],
  ['name', 'First letter'],
];

/** The second column. Names are it by themselves. */
const thenActions = (view: ViewState, onView: ChangeView): Action[] => {
  const then = thenOf(view);
  const now = then?.sort ?? 'name';
  const others = SORTS.filter((sort) => sort !== view.sort);
  return [
    ...others.map((sort): Action => ({ id: `then-${sort}`, label: LABELS[sort], isOn: now === sort, run: () => onView({ then: sort === 'name' ? undefined : { sort, isReversed: false } }) })),
    { id: 'then-turn', label: 'The other way around', isOn: then?.isReversed ?? false, isOff: now === view.sort, startsGroup: true, run: () => onView({ then: { sort: now, isReversed: !then?.isReversed } }) },
  ];
};

export const sortActions = (view: ViewState, onView: ChangeView): Action[] => [
  ...SORTS.map((sort): Action => ({ id: `sort-${sort}`, label: LABELS[sort], isOn: view.sort === sort, run: () => onView({ sort, isReversed: false }) })),
  { id: 'sort-turn', label: 'The other way around', isOn: view.isReversed, startsGroup: true, run: () => onView({ isReversed: !view.isReversed }) },
  { id: 'then', label: 'Then by', startsGroup: true, more: thenActions(view, onView), run: nothing },
];

export const groupActions = (view: ViewState, onView: ChangeView): Action[] =>
  GROUPINGS.map(([group, label], i) => ({ id: `group-${group}`, label, isOn: view.group === group, startsGroup: i === 1, run: () => onView({ group }) }));

export const sizeActions = (view: ViewState, onView: ChangeView): Action[] => GRID_SIZES.map(([gridSize, label]) => ({ id: `size-${gridSize}`, label, isOn: view.gridSize === gridSize, run: () => onView({ gridSize }) }));

/** The views in which pictures can be larger or smaller. */
export const hasSizes = ({ view }: ViewState) => view === 'grid' || view === 'photos';

/** All about the view in one menu, for a narrow pane. */
export const viewActions = (view: ViewState, onView: ChangeView): Action[] => [
  ...VIEWS.map(([key, label, icon]): Action => ({ id: `view-${key}`, label, icon, isOn: view.view === key, run: () => onView({ view: key }) })),
  ...(hasSizes(view) ? [{ id: 'sizes', label: 'Size of the pictures', icon: <GridIcon />, startsGroup: true, more: sizeActions(view, onView), run: nothing }] : []),
  { id: 'sorts', label: 'Sort by', icon: <SortIcon />, startsGroup: !hasSizes(view), more: sortActions(view, onView), run: nothing },
  { id: 'groups', label: 'Group by', icon: <GroupIcon />, more: groupActions(view, onView), run: nothing },
];
