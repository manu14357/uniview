import { useEffect, useState } from 'react';
import { api } from '../api';
import type { Entry } from '../entry';

/** What a file is now. Without an entry it could not be found, and `problem` says so in words. */
export interface Look {
  entry: Entry | null;
  problem: string;
}

/** So long an answer is good enough. A network drive is not asked again and again for the same files. */
const FRESH_MS = 10_000;
const NETWORK_FRESH_MS = 300_000;
/** For each drive: one that is away holds up only its own files. */
const AT_ONCE = 3;
const DRAW_MS = 80;
const MOST_KEPT = 20_000;

const known = new Map<string, Look & { time: number }>();
const networks = new Map<string, Promise<boolean>>();

/** The drive or the share that a path is on. */
export const rootOf = (path: string): string => (/^(?:[a-z]:|\\\\[^\\]+\\[^\\]+|\/Volumes\/[^/]+)/i.exec(path)?.[0] ?? '/').toLowerCase();

type Asks = Pick<typeof api, 'fileEntry' | 'safety'>;

function isOnNetwork(root: string, path: string, ask: Asks): Promise<boolean> {
  let answer = networks.get(root);
  if (!answer) {
    answer = ask.safety([path]).then(
      ({ isNetwork }) => isNetwork,
      () => true,
    );
    networks.set(root, answer);
  }
  return answer;
}

/** Looks whether files are still there, and tells of each: at once what is known, and then what is new. */
export async function lookAt(paths: readonly string[], ask: Asks, tell: (path: string, look: Look) => void, goesOn: () => boolean = () => true): Promise<void> {
  const drives = new Map<string, string[]>();
  for (const path of paths) {
    const root = rootOf(path);
    const own = drives.get(root);
    if (own) own.push(path);
    else drives.set(root, [path]);
  }
  if (known.size > MOST_KEPT) known.clear();
  const lookOn = async ([root, own]: [string, string[]]) => {
    const fresh = (await isOnNetwork(root, own[0], ask)) ? NETWORK_FRESH_MS : FRESH_MS;
    if (!goesOn()) return;
    const waiting = own.filter((path) => {
      const look = known.get(path);
      if (look) tell(path, look);
      return !look || Date.now() - look.time > fresh;
    });
    let next = 0;
    const work = async () => {
      while (next < waiting.length && goesOn()) {
        const path = waiting[next++];
        const look = await ask.fileEntry(path).then(
          (entry): Look => ({ entry, problem: '' }),
          (cause): Look => ({ entry: null, problem: String(cause) }),
        );
        known.set(path, { ...look, time: Date.now() });
        tell(path, look);
      }
    };
    await Promise.all(Array.from({ length: AT_ONCE }, work));
  };
  await Promise.all([...drives].map(lookOn));
}

/** What is known of files by now. Another list of paths looks again. */
export function useLooks(paths: readonly string[]): ReadonlyMap<string, Look> {
  const [looks, setLooks] = useState<ReadonlyMap<string, Look>>(() => new Map());
  useEffect(() => {
    let isCurrent = true;
    let news = new Map<string, Look>();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const draw = () => {
      timer = undefined;
      const fresh = news;
      news = new Map();
      setLooks((now) => new Map([...now, ...fresh]));
    };
    const tell = (path: string, look: Look) => {
      if (!isCurrent) return;
      news.set(path, look);
      timer ??= setTimeout(draw, DRAW_MS);
    };
    void lookAt(paths, api, tell, () => isCurrent);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [paths]);
  return looks;
}
