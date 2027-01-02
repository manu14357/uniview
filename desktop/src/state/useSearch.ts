import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { Listing, SearchQuery } from '../types';
import { withKept } from './listing';
import { nextNumber } from './numbers';
import type { Settings } from './settings';
import { useHeard } from './useHeard';

/** Asked for once the user stops typing. */
const WAIT_MS = 200;
const LEAST_LETTERS = 2;

/** One letter would find nearly everything. */
function isEnough({ words, extensions, isFoldersOnly, minSize, maxSize, since, until }: SearchQuery): boolean {
  return words.replace(/[*?\s]/g, '').length >= LEAST_LETTERS || extensions.length > 0 || isFoldersOnly === true || [minSize, maxSize, since, until].some((limit) => limit !== undefined);
}

/** Once a folder has answered this quickly, it is asked sooner. */
const QUICK_MS = 30;
const SHORT_WAIT_MS = 60;

interface Answer {
  /** What was asked. */
  key: string;
  path: string;
  found: Listing | null;
  problem: string;
}

/** Files and folders below a folder. What was found before stays until there is something new. Another `turn` searches again. */
export function useSearch(path: string, query: SearchQuery | null, settings: Settings, turn = 0): { found: Listing | null; isSearching: boolean; problem: string } {
  const [answer, setAnswer] = useState<Answer | null>(null);
  /** Hears that there is more than what the search of this number gave. */
  const more = useRef<{ id: number; hear: () => void } | null>(null);
  const quickPath = useRef<string | null>(null);
  useHeard<{ id: number }>('search-more', ({ id }) => more.current?.id === id && more.current.hear());
  const { mostFound } = settings;
  // What is shown in folders is found, too.
  const showsHidden = settings.searchesHidden || settings.showsHidden;
  /** Empty when there is nothing to search for. The query is another object each time, so its text is compared. */
  const wanted = query && isEnough(query) ? JSON.stringify(query) : '';
  const key = wanted && JSON.stringify([path, wanted, showsHidden, mostFound, turn]);

  useEffect(() => {
    if (!wanted) {
      setAnswer(null);
      return;
    }
    let isCurrent = true;
    let running: number | null = null;
    const end = (give: (before: Listing | null) => Pick<Answer, 'found' | 'problem'>) => {
      running = null;
      if (isCurrent) setAnswer((now) => ({ key, path, ...give(now?.path === path ? now.found : null) }));
    };
    const search = () => {
      const id = nextNumber();
      const started = performance.now();
      const fail = (cause: unknown) => end(() => ({ found: null, problem: String(cause) }));
      /** The first answer, and whether a later one is on its way, which can be quicker than the first. */
      let first: Listing | null = null;
      let isOver = false;
      const hear = () => {
        isOver = true;
        api.moreFound(id, started).then((found) => {
          // What only was put right was found as quickly as before.
          const time = first && !first.isPartial ? { readMs: first.readMs, totalMs: first.totalMs } : {};
          end((before) => ({ found: withKept(before, { ...found, ...time }), problem: '' }));
        }, fail);
      };
      running = id;
      more.current = { id, hear };
      api.searchFolder(id, path, JSON.parse(wanted) as SearchQuery, showsHidden, mostFound).then(
        (found) => {
          first = found;
          if (isCurrent) quickPath.current = found.readMs < QUICK_MS ? path : null;
          if (isOver) return;
          end((before) => ({ found: withKept(before, found), problem: '' }));
          // It goes on, and is to end when something else is searched.
          if (found.isPartial) running = id;
        },
        (cause) => (isOver ? undefined : fail(cause)),
      );
    };
    const timer = setTimeout(search, quickPath.current === path ? SHORT_WAIT_MS : WAIT_MS);
    return () => {
      isCurrent = false;
      more.current = null;
      clearTimeout(timer);
      if (running !== null) void api.stopSearch(running).catch(() => undefined);
    };
  }, [key, path, wanted, showsHidden, mostFound]);

  if (!wanted) return { found: null, isSearching: false, problem: '' };
  const isDone = answer?.key === key;
  return { found: answer?.path === path ? answer.found : null, isSearching: !isDone || answer.found?.isPartial === true, problem: isDone ? answer.problem : '' };
}
