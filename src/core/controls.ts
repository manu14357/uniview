import { createContext, useContext, useEffect, useRef, useSyncExternalStore, type ReactNode } from 'react';

/**
 * What the active renderer offers the toolbar. Every field is optional: the
 * toolbar shows only the controls a renderer provides.
 */
export interface ViewerControls {
  /** Current zoom, 1 = 100 % (for CAD: relative to "fit"). */
  zoom?: number;
  zoomIn?: () => void;
  zoomOut?: () => void;
  /** Reset to the default framing. */
  fit?: () => void;
  fitLabel?: string;
  rotate?: () => void;
  /** 1-based. */
  page?: number;
  pageCount?: number;
  goToPage?: (page: number) => void;
  /** "Page", "Sheet", ... */
  pageNoun?: string;
  /** There is something to see, and more of the file is still to come. */
  isLoading?: boolean;
  /** Renderer-specific toolbar items, shown before the generic actions. */
  tools?: ReactNode;
}

export interface ControlsStore {
  get: () => ViewerControls;
  set: (controls: ViewerControls) => void;
  subscribe: (listener: () => void) => () => void;
}

export function createControlsStore(): ControlsStore {
  let state: ViewerControls = {};
  const listeners = new Set<() => void>();
  return {
    get: () => state,
    set: (next) => {
      state = next;
      for (const listener of listeners) listener();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

export const ControlsContext = createContext<ControlsStore | null>(null);

/** Toolbar side: read the current controls. */
export function useControlsState(store: ControlsStore): ViewerControls {
  return useSyncExternalStore(store.subscribe, store.get, store.get);
}

/**
 * Renderer side: publish controls. Call on every render with fresh values;
 * the store is updated after commit, and cleared when the renderer unmounts.
 */
export function usePublishControls(controls: ViewerControls): void {
  const store = useContext(ControlsContext);
  const latest = useRef(controls);
  latest.current = controls;
  useEffect(() => {
    store?.set(latest.current);
  });
  useEffect(() => () => store?.set({}), [store]);
}
