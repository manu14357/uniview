import { useEffect, useState, useSyncExternalStore } from 'react';
import { useControlsState, type ControlsStore } from '../core/controls';

interface Times {
  /** From `performance.now()`, as all of them. */
  startedAt: number;
  /** When the file was first on screen. */
  shownAt?: number;
}

/** When a file was opened and shown. Kept outside of React's state: the viewer need not render for it. */
export interface LoadClock {
  get: () => Times | null;
  set: (times: Times | null) => void;
  subscribe: (listener: () => void) => () => void;
}

export function createLoadClock(): LoadClock {
  let times: Times | null = null;
  const listeners = new Set<() => void>();
  return {
    get: () => times,
    set: (next) => {
      times = next;
      listeners.forEach((listener) => listener());
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** Often enough to look like a clock. A small file is there before the first step. */
const STEP_MS = 100;

const inMs = (ms: number) => `${Math.max(1, Math.round(ms)).toLocaleString('en-US')} ms`;

/** How long a file takes to open: it counts until all of the file is there. */
export function LoadTime({ clock, store }: { clock: LoadClock; store: ControlsStore }) {
  const times = useSyncExternalStore(clock.subscribe, clock.get, clock.get);
  const { isLoading = false } = useControlsState(store);
  const isRunning = times !== null && (times.shownAt === undefined || isLoading);
  const [now, setNow] = useState(0);
  useEffect(() => {
    if (!isRunning) return;
    const timer = setInterval(() => setNow(performance.now()), STEP_MS);
    return () => {
      clearInterval(timer);
      if (isLoading) setNow(performance.now()); // the last of the file came just now
    };
  }, [isRunning, isLoading, times?.startedAt]);
  if (!times) return null;
  const { startedAt, shownAt } = times;
  const end = Math.max(now, shownAt ?? 0);
  if (end <= startedAt) return null;
  const shown = shownAt === undefined ? undefined : inMs(shownAt - startedAt);
  const total = inMs(end - startedAt);
  const title = isRunning
    ? 'Opening the file…'
    : shown === total
      ? 'Time to open the file'
      : `Time to open all of the file. The first of it was shown after ${shown}.`;
  return (
    <span className="uv-load-time" title={title} data-running={isRunning || undefined}>
      {total}
    </span>
  );
}
