import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { History } from '../types';
import { useHeard } from './useHeard';

/** What can be undone and redone. */
export function useHistory(): History {
  const [history, setHistory] = useState<History>({ undo: null, redo: null });
  const hasNews = useRef(false);
  useHeard<History>('history', (next) => {
    hasNews.current = true;
    setHistory(next);
  });
  useEffect(() => {
    api.history().then(
      // An event that came in the meantime is newer.
      (next) => !hasNews.current && setHistory(next),
      () => undefined,
    );
  }, []);
  return history;
}
