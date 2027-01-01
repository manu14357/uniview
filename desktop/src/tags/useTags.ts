import { createContext, useCallback, useMemo } from 'react';
import { useStored } from '../basket/useStored';
import { goodTags, idsOf, packedTags, pathsWith, TAGS, tagsIn, withMoved, withName, withTag, type Tag } from './tags';

export interface Tags {
  tags: readonly Tag[];
  /** The ids of the tags that a file or folder has. */
  of: (path: string) => readonly string[];
  set: (paths: readonly string[], id: string, isOn: boolean) => void;
  rename: (id: string, name: string) => void;
  /** To be told after something got another name or place. */
  moved: (from: string, to: string) => void;
  /** The paths of all that have a tag. */
  all: (id: string) => string[];
  /** The last change is only there until the app is closed: its store has no more room. */
  isFull: boolean;
}

/** One for the window. It is another object only when a tag or a name changed. */
export function useTags(): Tags {
  const { value: store, change, isFull } = useStored('tags', goodTags, packedTags);
  const set = useCallback((paths: readonly string[], id: string, isOn: boolean) => change((now) => withTag(now, paths, id, isOn)), [change]);
  const rename = useCallback((id: string, name: string) => change((now) => withName(now, id, name)), [change]);
  const moved = useCallback((from: string, to: string) => change((now) => withMoved(now, from, to)), [change]);
  return useMemo(() => ({ tags: tagsIn(store), of: (path) => idsOf(store, path), all: (id) => pathsWith(store, id), set, rename, moved, isFull }), [store, set, rename, moved, isFull]);
}

const NONE: readonly string[] = [];

/** For the rows and cards of files. Without a provider above them nothing has a tag. */
export const TagsContext = createContext<Pick<Tags, 'tags' | 'of'>>({ tags: TAGS, of: () => NONE });
