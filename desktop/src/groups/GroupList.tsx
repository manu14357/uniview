import type { MouseEvent } from 'react';
import { textsOf } from '../around/TabStrip';
import { plural } from '../state/formats';
import type { TabGroup } from '../state/groups';
import type { Point } from '../types';
import { GroupIcon } from './icons';
import { useDragOrder } from './useDragOrder';
import './groups.css';

interface GroupsProps {
  groups: readonly TabGroup[];
  /** In this window, in place of its tabs. */
  onOpen: (group: TabGroup) => void;
  onWindow: (group: TabGroup) => void;
  onMenu: (at: Point, group: TabGroup) => void;
}

/** Each tab in a line of its own. */
const titleOf = ({ tabs }: TabGroup) => tabs.all.map((tab) => textsOf(tab).title).join('\n');

const handlesOf = (group: TabGroup, { onWindow, onMenu }: GroupsProps) => ({
  title: titleOf(group),
  onAuxClick: (event: MouseEvent) => {
    if (event.button === 1) onWindow(group);
  },
  // The middle button starts to scroll otherwise.
  onMouseDown: (event: MouseEvent) => {
    if (event.button === 1) event.preventDefault();
  },
  onContextMenu: (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    onMenu({ x: event.clientX, y: event.clientY }, group);
  },
});

/** In the sidebar. */
export function GroupList({ onMove, ...props }: GroupsProps & { onMove: (from: number, to: number) => void }) {
  const { groups, onOpen } = props;
  const order = useDragOrder(groups.length, onMove);
  return (
    <ul ref={order.list} className="groups-list">
      {groups.map((group, at) => (
        <li key={group.id} className="place-pinned" {...order.rowOf(at)}>
          <button type="button" className="place" aria-label={`${group.name}, ${plural(group.tabs.all.length, 'tab')}`} {...order.handlesOf(at)} {...handlesOf(group, props)} onClick={() => order.isClick() && onOpen(group)}>
            <GroupIcon />
            <span className="groups-name">{group.name}</span>
            <span className="groups-count">{group.tabs.all.length}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** On the page Home. */
export function GroupCards(props: GroupsProps) {
  return (
    <section aria-labelledby="home-groups">
      <h2 id="home-groups">
        <GroupIcon size={15} /> Tab groups
      </h2>
      <div className="home-folders">
        {props.groups.map((group) => (
          <button key={group.id} type="button" className="home-folder groups-card" {...handlesOf(group, props)} onClick={() => props.onOpen(group)}>
            <GroupIcon size={20} />
            <span className="groups-about">
              <strong>{group.name}</strong>
              <span>{group.tabs.all.map((tab) => textsOf(tab).name).join(', ')}</span>
            </span>
          </button>
        ))}
      </div>
    </section>
  );
}
