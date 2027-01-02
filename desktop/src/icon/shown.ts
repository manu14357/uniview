import { useSyncExternalStore } from 'react';

/** Signs for files are all over the page, so this setting does not go through all that is between. */
let isShown = true;
const listeners = new Set<() => void>();

export function showSystemIcons(on: boolean) {
  if (on === isShown) return;
  isShown = on;
  listeners.forEach((tell) => tell());
}

const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => void listeners.delete(tell);
};

export const useSystemIcons = () => useSyncExternalStore(listen, () => isShown);
