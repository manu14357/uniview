import { EngineError, EngineHost } from '../shared/engineHost';
import { tiffEngineUrl } from './engineUrl';
import type { Area, TiffApi, TiffInfo, TiffPicture } from './protocol';

const host = new EngineHost<TiffApi>(
  () => new Worker(new URL('./tiff.worker.ts', import.meta.url), { type: 'module', name: 'uniview-tiff' }),
  tiffEngineUrl,
);

/** Start the worker and load the engine, so that a file only has to be read. */
export const prepareTiffEngine = () => host.prepare();

/** Pixels of a page that is drawn whole. More than a screen has; larger pages are drawn in pieces. */
export const WHOLE_PAGE_PIXELS = 6_000_000;

let nextFile = 1;

/** An opened TIFF file. Close it when it is no longer shown. */
export interface TiffFile {
  info: TiffInfo;
  /** The first page, drawn whole. */
  first: TiffPicture;
  draw: (page: number, area: Area, shrink: number, signal?: AbortSignal) => Promise<TiffPicture>;
  close: () => void;
}

/** The engine lost the file because its worker had to be replaced, now or before. */
const isGone = (error: unknown) => error instanceof EngineError && (error.restarted || error.code === 'closed');

/**
 * Open a TIFF file. `data` is kept: the worker gets a copy, or of a large file
 * the place on the disk, to read what it needs. Abort `signal`
 * when the file is no longer wanted before it is open.
 */
export async function openTiff(data: ArrayBuffer | Blob, signal?: AbortSignal): Promise<TiffFile> {
  const file = nextFile++;
  const close = () => void host.call('close', [file]).catch(() => undefined);
  /** Call the engine about this file, and once more after another one stopped it. */
  const attempt = async <T>(call: () => Promise<T>, before?: () => Promise<unknown>): Promise<T> => {
    try {
      return await call();
    } catch (error) {
      if (!isGone(error)) throw error;
      await before?.();
      return call();
    }
  };
  const open = () => {
    if (data instanceof Blob) return host.call('open', [file, data, WHOLE_PAGE_PIXELS], { signal });
    const copy = data.slice(0);
    return host.call('open', [file, copy, WHOLE_PAGE_PIXELS], { transfer: [copy], signal });
  };
  let closed = false;
  let reopening: Promise<unknown> | null = null;
  const reopen = () =>
    (reopening ??= open().finally(() => {
      reopening = null;
      if (closed) close();
    }));
  try {
    const { info, picture } = await attempt(open);
    return {
      info,
      first: picture,
      async draw(page, area, shrink, leaving) {
        await reopening;
        return attempt(() => host.call('draw', [file, page, area, shrink], { signal: leaving }), reopen);
      },
      close() {
        closed = true;
        close();
      },
    };
  } catch (error) {
    if (signal?.aborted) close();
    throw error;
  }
}
