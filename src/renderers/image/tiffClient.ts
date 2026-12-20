import { EngineHost } from '../shared/engineHost';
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

/** Open a TIFF file. `data` is handed to the worker and gone afterwards. */
export async function openTiff(data: ArrayBuffer): Promise<TiffFile> {
  const file = nextFile++;
  const { info, picture } = await host.call('open', [file, data, WHOLE_PAGE_PIXELS], { transfer: [data] });
  return {
    info,
    first: picture,
    draw: (page, area, shrink, signal) => host.call('draw', [file, page, area, shrink], { signal }),
    close: () => void host.call('close', [file]).catch(() => undefined),
  };
}
