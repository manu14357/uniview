import { useCallback, useEffect, useRef, useState } from 'react';
import { nextNumber } from '../state/numbers';
import { useHeard } from '../state/useHeard';
import { duplicatesApi, type Duplicates, type DuplicatesProgress, type KeepSet } from './api';
import { without } from './choice';

/** Looks for files with the same content. `isAllowed`: on a network drive the user is asked first. */
export function useDuplicates(paths: readonly string[], least: number, showsHidden: boolean, isAllowed: boolean) {
  const [found, setFound] = useState<Duplicates | null>(null);
  const [progress, setProgress] = useState<DuplicatesProgress | null>(null);
  const [problem, setProblem] = useState('');
  const [isChecking, setIsChecking] = useState(false);
  const [turn, setTurn] = useState(0);
  const running = useRef(0);
  // A new list with the same folders is no other search.
  const wanted = JSON.stringify(paths);

  useEffect(() => {
    setFound(null);
    setProgress(null);
    setProblem('');
    if (!isAllowed) return;
    const id = nextNumber();
    let isCurrent = true;
    running.current = id;
    const end = () => {
      running.current = 0;
      setProgress(null);
    };
    duplicatesApi.find(id, JSON.parse(wanted) as string[], least, showsHidden).then(
      (all) => {
        if (!isCurrent) return;
        end();
        setFound(all);
      },
      (cause) => {
        if (!isCurrent) return;
        end();
        setProblem(String(cause));
      },
    );
    return () => {
      isCurrent = false;
      // Also a check of what this search found.
      if (running.current) void duplicatesApi.stop(running.current).catch(() => undefined);
      running.current = 0;
      setIsChecking(false);
    };
  }, [wanted, least, showsHidden, isAllowed, turn]);
  useHeard<DuplicatesProgress>('duplicates', (news) => news.id === running.current && setProgress(news));

  /** Compares the copies once more. Gives `null` when that was ended. */
  const check = useCallback(async (sets: KeepSet[]) => {
    const id = nextNumber();
    running.current = id;
    setProblem('');
    setIsChecking(true);
    try {
      const checked = await duplicatesApi.check(id, sets);
      return running.current === id ? checked : null;
    } catch (cause) {
      if (running.current === id) setProblem(String(cause));
      return null;
    } finally {
      if (running.current === id) {
        running.current = 0;
        setIsChecking(false);
        setProgress(null);
      }
    }
  }, []);
  const stopCheck = useCallback(() => {
    void duplicatesApi.stop(running.current).catch(() => undefined);
    running.current = 0;
    setIsChecking(false);
    setProgress(null);
  }, []);
  const again = useCallback(() => setTurn((count) => count + 1), []);
  const remove = useCallback((gone: readonly string[]) => setFound((now) => now && { ...now, groups: without(now.groups, new Set(gone)) }), []);

  return { found, progress, problem, isChecking, check, stopCheck, again, remove };
}
