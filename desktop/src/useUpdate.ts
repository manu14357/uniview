import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from './api';

/** For an app that stays open. */
const CHECK_MS = 6 * 60 * 60 * 1000;
const REOPEN = 'reopen';

export interface Newer {
  version: string;
  /** Found at the start of the app: it is used once the new version is installed. */
  isNeeded: boolean;
}

/** The files that were open before the app was updated. They are only given once. */
export function takeReopened(): string[] {
  try {
    const paths: unknown = JSON.parse(localStorage.getItem(REOPEN) ?? '[]');
    return Array.isArray(paths) ? paths.filter((path) => typeof path === 'string') : [];
  } catch {
    return [];
  } finally {
    localStorage.removeItem(REOPEN);
  }
}

/** Downloads and installs the new version, which then opens these files again. */
export async function installUpdate(open: string[], tell: (part: number | null) => void) {
  localStorage.setItem(REOPEN, JSON.stringify(open));
  try {
    await api.installUpdate(({ done, all }) => tell(all ? Math.min(done / all, 1) : null));
  } catch (cause) {
    localStorage.removeItem(REOPEN);
    throw cause;
  }
}

/**
 * Asks for a newer version at the start, and now and then while the app is open.
 * Without a connection there is nothing to tell, and the app works as it is.
 */
export function useUpdate(isMain: boolean): { newer: Newer | null; check: () => Promise<boolean>; putOff: () => void } {
  const [newer, setNewer] = useState<Newer | null>(null);
  const isPutOff = useRef(false);
  const look = useCallback(async (isNeeded: boolean) => {
    const version = await api.newerVersion();
    if (version) setNewer((now) => (now?.version === version ? now : { version, isNeeded }));
    return version !== null;
  }, []);
  useEffect(() => {
    // Further windows leave it to the first one.
    if (!isMain) return;
    void look(true).catch(() => undefined);
    const timer = setInterval(() => !isPutOff.current && void look(false).catch(() => undefined), CHECK_MS);
    return () => clearInterval(timer);
  }, [look, isMain]);
  const check = useCallback(() => {
    isPutOff.current = false;
    return look(false);
  }, [look]);
  const putOff = useCallback(() => {
    isPutOff.current = true;
    setNewer(null);
  }, []);
  return { newer, check, putOff };
}
