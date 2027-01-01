import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef } from 'react';

/** Calls `tell` with what each event of this name brings. */
export function useHeard<T>(name: string, tell: (payload: T) => void) {
  const latest = useRef(tell);
  useEffect(() => {
    latest.current = tell;
  });
  useEffect(() => {
    let isCurrent = true;
    const heard = listen<T>(name, ({ payload }) => {
      // It still comes for a moment after it was ended.
      if (isCurrent) latest.current(payload);
    });
    return () => {
      isCurrent = false;
      heard.then((end) => end()).catch(() => undefined);
    };
  }, [name]);
}
