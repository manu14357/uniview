import { useMemo } from 'react';
import { moved } from '../around/Sidebar';
import { useStored } from '../basket/useStored';
import { goodGroups, withBack, withGroupName, withoutGroup, withSaved, withTabs, type TabGroup } from '../state/groups';
import type { Tabs } from '../state/tabs';

const first = (kept: unknown): readonly TabGroup[] => goodGroups(kept);
const asIs = (groups: readonly TabGroup[]) => groups;

/** The groups of tabs that the user saved, the same in all windows of the app. */
export function useGroups() {
  const { value: groups, change, isFull } = useStored('groups', first, asIs);
  return useMemo(
    () => ({
      groups,
      /** The last change is only there until the app is closed: the store has no more room. */
      isFull,
      save: (name: string, tabs: Tabs) => change((now) => withSaved(now, name, tabs)),
      replace: (id: number, tabs: TabGroup['tabs']) => change((now) => withTabs(now, id, tabs)),
      rename: (id: number, name: string) => change((now) => withGroupName(now, id, name)),
      remove: (id: number) => change((now) => withoutGroup(now, id)),
      bringBack: (group: TabGroup, at: number) => change((now) => withBack(now, group, at)),
      move: (from: number, to: number) => change((now) => moved(now, from, to)),
    }),
    [groups, isFull, change],
  );
}
