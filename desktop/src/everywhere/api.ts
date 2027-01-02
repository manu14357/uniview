import { invoke } from '@tauri-apps/api/core';
import type { Entry } from '../entry';

/** What UniView does within the system, as src-tauri/src/background.rs gives it. It is kept there and by the system, not with the settings. */
export interface SystemState {
  keepsRunning: boolean;
  startsWithSystem: boolean;
  /** Whether Win+E opens UniView. `null` on a Mac. */
  opensByKeys: boolean | null;
  finds: boolean;
  /** Written as the page writes keys. */
  finderKeys: string;
  /** Why these keys do not work, or empty. */
  finderProblem: string;
}

/** What a window is asked to show from outside of it, by the event `show-here`. */
export type Asked = { what: 'settings' } | { what: 'path'; path: string };

/** All that change something give how it is now. */
export const systemApi = {
  state: () => invoke<SystemState>('background_state'),
  /** Shows a window that waits in the background. */
  comeForward: () => invoke<void>('come_forward'),
  keepRunning: (isOn: boolean) => invoke<SystemState>('keep_running', { isOn }),
  startWithSystem: (isOn: boolean) => invoke<SystemState>('start_with_system', { isOn }),
  openByKeys: (isOn: boolean) => invoke<SystemState>('open_by_keys', { isOn }),
  setFinder: (isOn: boolean, keys: string) => invoke<SystemState>('finder_set', { isOn, keys }),
  /** While new keys are waited for, the old ones open nothing. Pressed, they come as the event `finder-keys`. */
  holdFinder: (isHeld: boolean) => invoke<void>('finder_hold', { isHeld }),
};

/** For the small window of the search. */
export const finderApi = {
  /** The entries of the start menu, or the apps of a Mac. */
  programs: () => invoke<Entry[]>('finder_programs'),
  show: () => invoke<void>('finder_show'),
  hide: () => invoke<void>('finder_hide'),
  /** Opens it in a window with tabs, or shows it in its folder there. */
  open: (path: string, isShown: boolean) => invoke<void>('finder_open', { path, isShown }),
};
