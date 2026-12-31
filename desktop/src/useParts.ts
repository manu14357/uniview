import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { ResolveFile } from '../../src';
import { api, partsOf, type Entry, type Part, type PartsSearch } from './api';

/** The viewer asks for all parts soon after one another. When it has asked for none for so long, it knows all of them. */
const QUIET_MS = 1200;

const NOTHING = { elsewhere: [], files: [], missing: [] };

export interface Parts {
  resolveFile: ResolveFile;
  /** Counts up when more parts are there: the viewer then reads the assembly again. */
  round: number;
  /** While the drives are searched. */
  search: PartsSearch | null;
  /** Parts that are not where the assembly says. */
  elsewhere: Part[];
  /** All that were found. */
  files: Entry[];
  /** The stored paths of those that are nowhere. */
  missing: string[];
  stop: () => void;
  /** Looks through all drives for the missing parts, or goes on with that. */
  look: () => void;
  /** All drives were searched to their end. */
  isAllSeen: boolean;
}

/**
 * The parts of an assembly, by the paths that it stores: there, or where its
 * project was moved to. Drives are only searched when the user asks for it.
 */
export function useParts(entry: Entry): Parts {
  const [round, setRound] = useState(0);
  const [search, setSearch] = useState<PartsSearch | null>(null);
  const [found, setFound] = useState<{ elsewhere: Part[]; files: Entry[]; missing: string[] }>(NOTHING);
  const answers = useRef(new Map<string, Part | null>());
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [isAllSeen, setIsAllSeen] = useState(false);
  const { path, modified } = entry;

  const look = useCallback(
    (missing: string[]) => {
      api.searchParts(path, missing).then(
        (count) => {
          setSearch(null);
          if (!count) return;
          answers.current.clear();
          setRound((n) => n + 1);
        },
        () => setSearch(null),
      );
    },
    [path],
  );

  const settle = useCallback(() => {
    const all = [...answers.current];
    const missing = all.filter(([, part]) => !part).map(([stored]) => stored);
    setFound({ elsewhere: all.flatMap(([, part]) => (part && part.way !== 'near' ? [part] : [])), files: all.flatMap(([, part]) => (part ? [part.entry] : [])), missing });
  }, []);

  useEffect(() => {
    answers.current.clear();
    setFound(NOTHING);
    setSearch(null);
    setIsAllSeen(false);
    setRound(0);
    const heard = listen<PartsSearch>('parts-search', ({ payload }) => {
      if (payload.from !== path) return;
      setSearch(payload.isDone ? null : payload);
      if (payload.isDone) setIsAllSeen(!payload.hasMore);
    });
    return () => {
      clearTimeout(timer.current);
      void heard.then((end) => end());
    };
  }, [path, modified]);

  const resolveFile = useMemo(
    () =>
      partsOf({ path } as Entry, (stored, part) => {
        answers.current.set(stored, part);
        clearTimeout(timer.current);
        timer.current = setTimeout(settle, QUIET_MS);
      }) as ResolveFile,
    [path, settle],
  );
  const stop = useCallback(() => {
    void api.stopPartsSearch();
    setSearch(null);
  }, []);
  return { resolveFile, round, search, ...found, stop, look: () => look(found.missing), isAllSeen };
}
