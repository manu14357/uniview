import { useEffect, useState } from 'react';
import { api } from '../api';
import type { Listing, SearchQuery } from '../types';
import { withKept } from './listing';
import { nextNumber } from './numbers';
import type { Settings } from './settings';

/** Asked for once the user stops typing. */
const WAIT_MS = 200;
const LEAST_LETTERS = 2;

/** One letter would find nearly everything. */
function isEnough({ words, extensions, isFoldersOnly, minSize, maxSize, since, until }: SearchQuery): boolean {
  return words.replace(/[*?\s]/g, '').length >= LEAST_LETTERS || extensions.length > 0 || isFoldersOnly === true || [minSize, maxSize, since, until].some((limit) => limit !== undefined);
}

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
    const timer = setTimeout(() => {
      running = nextNumber();
      api.searchFolder(running, path, JSON.parse(wanted) as SearchQuery, showsHidden, mostFound).then(
        (found) => end((before) => ({ found: withKept(before, found), problem: '' })),
        (cause) => end(() => ({ found: null, problem: String(cause) })),
      );
    }, WAIT_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
      if (running !== null) void api.stopSearch(running).catch(() => undefined);
    };
  }, [key, path, wanted, showsHidden, mostFound]);

  if (!wanted) return { found: null, isSearching: false, problem: '' };
  const isDone = answer?.key === key;
  return { found: answer?.path === path ? answer.found : null, isSearching: !isDone, problem: isDone ? answer.problem : '' };
}
