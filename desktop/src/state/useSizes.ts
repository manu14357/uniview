import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { FolderSize } from '../types';
import { nextNumber } from './numbers';
import { useHeard } from './useHeard';

/** Numbers that count up are drawn no more often than this. */
const DRAW_MS = 100;

const isCounted = (running: ReadonlyMap<number, string[]>, path: string) => [...running.values()].some((paths) => paths.includes(path));

/** Half a number would look like a whole one. */
const onlyWhole = (sizes: ReadonlyMap<string, FolderSize>) => new Map([...sizes].filter(([, { isDone }]) => isDone));

/** What is in folders and all below them, once it was asked for. */
export function useSizes() {
  const [sizes, setSizes] = useState<ReadonlyMap<string, FolderSize>>(() => new Map());
  /** Which folders are counted now, by the number of the request. */
  const running = useRef(new Map<number, string[]>());
  const news = useRef(new Map<string, FolderSize>());
  const timer = useRef<ReturnType<typeof setTimeout>>();

  const draw = useCallback(() => {
    clearTimeout(timer.current);
    timer.current = undefined;
    if (!news.current.size) return;
    const fresh = news.current;
    news.current = new Map();
    setSizes((now) => new Map([...now, ...fresh]));
  }, []);

  useHeard<FolderSize>('folder-size', (size) => {
    // Another pane may have asked for other folders.
    if (!isCounted(running.current, size.path)) return;
    news.current.set(size.path, size);
    timer.current ??= setTimeout(draw, DRAW_MS);
  });

  const measure = useCallback(
    (paths: string[]) => {
      const asked = [...new Set(paths)].filter((path) => !isCounted(running.current, path));
      if (!asked.length) return;
      const id = nextNumber();
      running.current.set(id, asked);
      const end = (found: FolderSize[]) => {
        // Not after it was stopped.
        if (!running.current.delete(id)) return;
        found.forEach((size) => news.current.set(size.path, size));
        draw();
      };
      api.measureFolders(id, asked).then(end, () => {
        end([]);
        setSizes(onlyWhole);
      });
    },
    [draw],
  );

  const stop = useCallback(() => {
    const ids = [...running.current.keys()];
    if (!ids.length) return;
    running.current.clear();
    ids.forEach((id) => void api.stopMeasuring(id).catch(() => undefined));
    clearTimeout(timer.current);
    timer.current = undefined;
    news.current.clear();
    setSizes(onlyWhole);
  }, []);
  useEffect(() => stop, [stop]);

  return { sizes, measure, stop };
}
