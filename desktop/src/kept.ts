import { useEffect, useState } from 'react';

/** Like `useState`, but still there the next time the app is started. */
export function useKept<T>(name: string, first: T): [T, (change: T | ((now: T) => T)) => void] {
  const [value, setValue] = useState<T>(() => {
    try {
      const kept = JSON.parse(localStorage.getItem(name) ?? 'null') as T | null;
      if (kept === null) return first;
      // A later version of the app can have more in it.
      return typeof first === 'object' && !Array.isArray(first) ? { ...first, ...kept } : kept;
    } catch {
      return first;
    }
  });
  useEffect(() => localStorage.setItem(name, JSON.stringify(value)), [name, value]);
  // Another window of the app may change it, too.
  useEffect(() => {
    const onStorage = (event: StorageEvent) => event.key === name && event.newValue !== null && setValue(JSON.parse(event.newValue) as T);
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [name]);
  return [value, setValue];
}
