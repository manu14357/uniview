import { useEffect, useRef, useState } from 'react';
import { useHeard } from '../state/useHeard';
import { nearbyApi, type NearbyState } from './api';

/** What Nearby is doing, or `null` until that is known. Everything that changes it is in `nearbyApi`. */
export function useNearby(): NearbyState | null {
  const [state, setState] = useState<NearbyState | null>(null);
  const hasNews = useRef(false);
  useHeard<NearbyState>('nearby', (next) => {
    hasNews.current = true;
    setState(next);
  });
  useEffect(() => {
    nearbyApi.state().then(
      // An event that came in the meantime is newer.
      (first) => !hasNews.current && setState(first),
      () => undefined,
    );
  }, []);
  return state;
}
