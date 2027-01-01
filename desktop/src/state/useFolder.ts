import { useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { Listing } from '../types';
import { withKept } from './listing';
import type { Settings } from './settings';
import { useHeard } from './useHeard';

/** A quick answer shows no sign of waiting. */
const SLOW_MS = 200;
/** Files may have changed while the window was not in use, but not when it was left for a moment. */
const OLD_MS = 10_000;
/** Between two readings because of changes: many come at once when files are copied. */
const LEAST_PAUSE_MS = 150;
const MOST_PAUSE_MS = 5000;

const MOST_FOLDERS = 30;
/** All of them together, so that a few very full folders do not fill the memory. */
const MOST_ENTRIES = 400_000;

/** The folders used last, the latest one last. */
const cache = new Map<string, Listing>();

function keep(key: string, listing: Listing) {
  cache.delete(key);
  cache.set(key, listing);
  let count = 0;
  for (const { entries } of cache.values()) count += entries.length;
  for (const [old, { entries }] of cache) {
    if (old === key || (cache.size <= MOST_FOLDERS && count <= MOST_ENTRIES)) return;
    cache.delete(old);
    count -= entries.length;
  }
}

/** What each pane is to watch next. */
const toWatch = new Map<string, string | null>();
const isSending = new Set<string>();

/** One after the other for each pane: the calls may overtake each other on their way, and then the wrong folder would be watched. */
async function watch(pane: string, path: string | null) {
  toWatch.set(pane, path);
  if (isSending.has(pane)) return;
  isSending.add(pane);
  // Leaving one folder and going to the next one happens in the same moment: only the last one counts.
  await Promise.resolve();
  while (toWatch.has(pane)) {
    const next = toWatch.get(pane) ?? null;
    toWatch.delete(pane);
    // Some places cannot be watched, such as an archive.
    await api.watch(pane, next).catch(() => undefined);
  }
  isSending.delete(pane);
}

interface Answer {
  key: string;
  listing: Listing | null;
  problem: string;
}

/** What is in a folder: at once when it was shown before, and read again in any case. It follows what changes there. */
export function useFolder(pane: string, path: string, settings: Settings, turn: number): { listing: Listing | null; problem: string; isLoading: boolean } {
  const { showsHidden } = settings;
  const key = `${showsHidden ? 'all' : 'some'} ${path}`;
  const [answer, setAnswer] = useState<Answer>({ key: '', listing: null, problem: '' });
  const [slowKey, setSlowKey] = useState('');
  /** Reads the folder again: now, or when the last reading is some time ago. */
  const again = useRef<(how: 'now' | 'soon' | 'if-old') => void>(() => undefined);

  useEffect(() => {
    let isCurrent = true;
    let isReading = false;
    let hasChanged = false;
    let began = 0;
    let ended = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const read = () => {
      clearTimeout(timer);
      timer = undefined;
      isReading = true;
      hasChanged = false;
      began = performance.now();
      const slow = setTimeout(() => isCurrent && setSlowKey(key), SLOW_MS);
      const end = (next: Answer) => {
        clearTimeout(slow);
        if (!isCurrent) return;
        isReading = false;
        ended = performance.now();
        setSlowKey('');
        setAnswer(next);
        if (hasChanged) readSoon();
      };
      api.listFolder(path, showsHidden).then(
        (listing) => {
          const next = withKept(cache.get(key) ?? null, listing);
          // Also when the user has gone on: it may be the way back.
          keep(key, next);
          end({ key, listing: next, problem: '' });
        },
        (cause) => {
          cache.delete(key);
          end({ key, listing: null, problem: String(cause) });
        },
      );
    };
    const readSoon = () => {
      if (timer !== undefined) return;
      // A slow drive gets more time between two readings.
      const pause = Math.min(Math.max((ended - began) * 3, LEAST_PAUSE_MS), MOST_PAUSE_MS);
      timer = setTimeout(read, Math.max(ended + pause - performance.now(), 0));
    };

    again.current = (how) => {
      if (how === 'if-old' && (isReading || performance.now() - ended < OLD_MS)) return;
      // What is read now may already be too old.
      if (isReading) hasChanged = true;
      else if (how === 'soon') readSoon();
      else read();
    };
    void watch(pane, path);
    read();
    return () => {
      isCurrent = false;
      clearTimeout(timer);
      again.current = () => undefined;
      setSlowKey('');
      void watch(pane, null);
    };
  }, [pane, path, showsHidden, key]);

  const lastTurn = useRef(turn);
  useEffect(() => {
    if (lastTurn.current === turn) return;
    lastTurn.current = turn;
    again.current('now');
  }, [turn]);
  useHeard<{ pane: string }>('changed', (change) => change.pane === pane && again.current('soon'));
  useEffect(() => {
    const onFocus = () => again.current('if-old');
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, []);

  // In the same moment as the path changes, and not after the first answer.
  const { listing, problem } = answer.key === key ? answer : { listing: cache.get(key) ?? null, problem: '' };
  return { listing, problem, isLoading: slowKey === key };
}
