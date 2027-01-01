import { useCallback, useEffect, useRef, useState } from 'react';

function read(name: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(name) ?? 'null');
  } catch {
    return null;
  }
}

/**
 * Something that is still there the next time the app is started, and the same in all its windows.
 * `good` makes it from whatever is in the store, and `packed` is what goes there. Both stay the same functions.
 */
export function useStored<T>(name: string, good: (kept: unknown) => T, packed: (value: T) => unknown) {
  const [value, setValue] = useState<T>(() => good(read(name)));
  const [isFull, setIsFull] = useState(false);
  /** Several changes can come before the next drawing. */
  const latest = useRef(value);
  /** What the store has. */
  const stored = useRef(value);

  const change = useCallback((next: (now: T) => T) => {
    latest.current = next(latest.current);
    setValue(latest.current);
  }, []);
  useEffect(() => {
    if (stored.current === value) return;
    stored.current = value;
    try {
      localStorage.setItem(name, JSON.stringify(packed(value)));
      setIsFull(false);
    } catch {
      setIsFull(true);
    }
  }, [name, packed, value]);
  useEffect(() => {
    // Only other windows of the app hear of a change this way.
    const onStorage = ({ key }: StorageEvent) => {
      if (key !== name) return;
      const given = good(read(name));
      latest.current = given;
      stored.current = given;
      setValue(given);
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [name, good]);

  return { value, latest, change, isFull };
}
