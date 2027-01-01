import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useHeard } from '../state/useHeard';
import { usageApi, type UsageNode, type UsageProgress } from './api';
import { isComplete, replaced, trailOf } from './tree';

const LEVELS = 3;

/** All windows hear of all counts, so each window begins with a number of its own. */
let lastId = Math.floor(Math.random() * 2 ** 40);

interface Counted {
  root: UsageNode;
  /** Of the last count. */
  ms: number;
  /** The folders that were counted from. Once more would say the same. */
  from: ReadonlySet<string>;
}

/** What is in a folder and how large it is. Going down uses what is known already, and counts again only for what is deeper. */
export function useDiskUse(path: string) {
  const [shown, setShown] = useState(path);
  const [counted, setCounted] = useState<Counted | null>(null);
  const [progress, setProgress] = useState<UsageProgress | null>(null);
  const [problem, setProblem] = useState('');
  const [turn, setTurn] = useState(0);
  const running = useRef(0);
  const latest = useRef(counted);
  latest.current = counted;

  const trail = useMemo(() => counted && trailOf(counted.root, shown), [counted, shown]);
  const folder = trail?.[trail.length - 1] ?? null;
  const wanted = folder && (isComplete(folder) || counted?.from.has(shown)) ? null : shown;

  useEffect(() => {
    if (wanted === null) return;
    const id = ++lastId;
    const started = performance.now();
    let isCurrent = true;
    running.current = id;
    setProgress(null);
    setProblem('');
    usageApi.diskUsage(id, wanted, LEVELS).then(
      (found) => {
        if (!isCurrent) return;
        const ms = performance.now() - started;
        const now = latest.current;
        running.current = 0;
        if (now && trailOf(now.root, found.path)) {
          setCounted({ root: replaced(now.root, found.path, found), ms, from: new Set([...now.from, wanted]) });
          return;
        }
        // The path as the system writes it.
        setShown(found.path);
        setCounted({ root: found, ms, from: new Set([found.path]) });
      },
      (cause) => {
        if (!isCurrent) return;
        running.current = 0;
        setProblem(String(cause));
      },
    );
    return () => {
      isCurrent = false;
      if (running.current !== id) return;
      running.current = 0;
      void usageApi.stopUsage(id).catch(() => undefined);
    };
  }, [wanted, turn]);
  useHeard<UsageProgress>('usage', (news) => news.id === running.current && setProgress(news));

  const go = useCallback((to: string) => {
    setProblem('');
    setShown(to);
  }, []);
  const again = useCallback(() => {
    setCounted(null);
    setTurn((count) => count + 1);
  }, []);
  /** They are not there any more. */
  const remove = useCallback((paths: readonly string[]) => setCounted((now) => now && { ...now, root: paths.reduce((root, one) => replaced(root, one, null), now.root) }), []);

  return { shown, folder, root: counted?.root ?? null, ms: counted?.ms ?? 0, progress, problem, isCounting: wanted !== null && !problem, go, again, remove };
}
