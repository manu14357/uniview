import { getCurrentWebview } from '@tauri-apps/api/webview';

let looked: Promise<boolean> = Promise.resolve(false);

/** For a window that is made ready for later. Call this before its page is told to be drawn. */
export async function waitForLook(isHidden: boolean): Promise<void> {
  if (!isHidden) return;
  let see: (wasHidden: boolean) => void = () => undefined;
  looked = new Promise((resolve) => (see = resolve));
  await getCurrentWebview().once('shown', () => see(true));
}

/** Once somebody looks at this window. What costs time or memory waits for that. Gives whether the window was hidden before. */
export const whenLookedAt = (): Promise<boolean> => looked;
