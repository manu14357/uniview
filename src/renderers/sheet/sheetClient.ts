import type { LargeFile } from '../../core/largeFile';
import { EngineFile } from '../shared/engineFile';
import { type CallOptions, type EngineError, EngineHost, isGone } from '../shared/engineHost';
import { sheetEngineUrl } from './engineUrl';
import type { OpenedWorkbook, SheetApi } from './protocol';

const host = new EngineHost<SheetApi>(
  () => new Worker(new URL('./sheet.worker.ts', import.meta.url), { type: 'module', name: 'uniview-sheet' }),
  sheetEngineUrl,
);

/** Start the worker and the spreadsheet engine, so that a file only has to be read. */
export const prepareSheetEngine = () => host.prepare();

/** The size of the viewer is not known yet; the window is never smaller. */
export const windowSize = () => ({ width: window.innerWidth, height: window.innerHeight });

type FileMethod = 'sheet' | 'more' | 'tiles' | 'cell' | 'copy' | 'drawings' | 'picture' | 'place';
/** What each call needs besides the number of the file. */
type FileArgs = {
  [M in FileMethod]: Parameters<SheetApi[M]> extends [number, ...infer Rest] ? Rest : never;
};

/** An open spreadsheet. Close it when it is no longer shown. */
export class SheetFile {
  /** What was shown first. */
  opened!: OpenedWorkbook;
  /**
   * The file was opened again in another worker, which knows nothing of the
   * looks and pictures that the page has; it has read all rows of the sheet.
   */
  onReopen: () => void = () => undefined;
  private readonly file: EngineFile<OpenedWorkbook>;

  private constructor(
    data: ArrayBuffer | LargeFile,
    kind: string,
    /** The sheet that is shown. */
    public index: number,
    password?: string,
  ) {
    this.file = new EngineFile({
      open: async (id, signal) => {
        const attempt = async () => {
          if (!(data instanceof ArrayBuffer)) return host.call('openLarge', [id, await data.toBlob(), kind, this.index, windowSize()], { signal });
          const copy = data.slice(0);
          const args: Parameters<SheetApi['open']> = [id, copy, kind, this.index, windowSize(), password];
          return host.call('open', args, { transfer: [copy], signal });
        };
        // A file in front of this one may stop the engine twice, since it is given a second chance as well.
        const opened = await attempt().catch((error: unknown) => {
          if (isGone(error) && (error as EngineError).code !== 'stopped') return attempt();
          throw error;
        });
        if (this.opened) await this.catchUp(id, opened);
        return opened;
      },
      close: (id) => host.call('close', [id]),
    });
  }

  /**
   * Open a file. `data` is kept, also for the download button: the worker gets
   * a copy. Abort `signal` when the file is no longer wanted before it is open.
   */
  static async open(
    data: ArrayBuffer | LargeFile,
    kind: string,
    page: number,
    password?: string,
    signal?: AbortSignal,
  ): Promise<SheetFile> {
    const sheet = new SheetFile(data, kind, Math.max(1, page) - 1, password);
    sheet.opened = await sheet.file.open(signal);
    sheet.index = sheet.opened.page.index;
    return sheet;
  }

  /** Call the engine about this file. The arguments are asked for anew when it had to be opened again. */
  call<M extends FileMethod>(method: M, args: () => [...FileArgs[M]], options?: CallOptions) {
    return this.file.call((id) => host.call(method, [id, ...args()] as unknown as Parameters<SheetApi[M]>, options));
  }

  close(): void {
    this.file.close();
  }

  /** The page counts on the rows that were read before. */
  private async catchUp(id: number, { page }: OpenedWorkbook): Promise<void> {
    let isComplete = page.head.complete;
    while (!isComplete) isComplete = !!(await host.call('more', [id, page.index])).page;
    this.onReopen();
  }
}

/** A file on its way to be open. */
export interface SheetOpening {
  file: Promise<SheetFile>;
  /** Not wanted any more: closes the file, also when it is open already. */
  drop: () => void;
}

function openSheet(data: ArrayBuffer | LargeFile, kind: string, page: number, password?: string): SheetOpening {
  const controller = new AbortController();
  const file = SheetFile.open(data, kind, page, password, controller.signal);
  const drop = () => {
    controller.abort();
    file.then(
      (opened) => opened.close(),
      () => undefined,
    );
  };
  return { file, drop };
}

/** Reads started before the viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, SheetOpening>();

/**
 * Start reading a spreadsheet as soon as its bytes are there: the worker reads
 * while the page shows the viewer, which takes the result with {@link takeSheetRead}.
 */
export function startSheetRead(data: ArrayBuffer, kind: string, page: number): void {
  if (typeof Worker === 'undefined') return;
  const opening = openSheet(data, kind, page);
  opening.file.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** Give up a read that no viewer takes. */
export function dropSheetRead(data: ArrayBuffer): void {
  started.get(data)?.drop();
  started.delete(data);
}

/** The read that was started for these bytes, or a new one; a password needs a new one. */
export function takeSheetRead(data: ArrayBuffer, kind: string, page: number, password?: string, large?: LargeFile): SheetOpening {
  const opening = (password === undefined && started.get(data)) || openSheet(large ?? data, kind, page, password);
  started.delete(data);
  return opening;
}
