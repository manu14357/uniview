import { useCallback, useEffect, useRef } from 'react';
import { useNearby } from '../nearby/useNearby';
import { useHeard } from '../state/useHeard';
import type { Job } from '../types';
import { systemApi } from './api';
import { whenLookedAt } from './look';

/** A window that waits in the background comes forward for a question, which nobody would see otherwise. */
export function ComesForward() {
  const isAway = useRef(true);
  const come = useCallback(() => {
    if (!isAway.current) return;
    isAway.current = false;
    void systemApi.comeForward().catch(() => undefined);
  }, []);
  useEffect(() => void whenLookedAt().then(() => (isAway.current = false)), []);
  useHeard<Job>('job', ({ state }) => state === 'asking' && come());
  const isAsked = (useNearby()?.asks.length ?? 0) > 0;
  useEffect(() => {
    if (isAsked) come();
  }, [isAsked, come]);
  return null;
}
