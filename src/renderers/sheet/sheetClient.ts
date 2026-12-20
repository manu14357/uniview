import { type CallOptions, EngineError, EngineHost } from '../shared/engineHost';
import { sheetEngineUrl } from './engineUrl';
import type { OpenedWorkbook, SheetApi } from './protocol';

const host = new EngineHost<SheetApi>(
  () => new Worker(new URL('./sheet.worker.ts', import.meta.url), { type: 'module', name: 'uniview-sheet' }),
  sheetEngineUrl,
);

/** Start the worker and the spreadsheet engine, so that a file only has to be read. */
export const prepareSheetEngine = () => host.prepare();

/**
 * The page numbers the files, not the worker: a worker that had to be replaced
 * would give the same numbers to other files.
 */
let nextFile = 1;

/** The size of the viewer is not known yet; the window is never smaller. */
export const windowSize = () => ({ width: window.innerWidth, height: window.innerHeight });

const closeInEngine = (id: number) => void host.call('close', [id]).catch(() => undefined); // gone with its worker

/** Another file stopped the engine, and this call went down with it. */
const isInterrupted = (error: unknown) => error instanceof EngineError && error.restarted && error.code !== 'stopped';

type FileMethod = 'sheet' | 'more' | 'tiles' | 'cell' | 'copy' | 'drawings' | 'picture' | 'place';
/** What each call needs besides the number of the file. */
type FileArgs = {
  [M in FileMethod]: Parameters<SheetApi[M]> extends [number, ...infer Rest] ? Rest : never;
};

/** An open spreadsheet. Close it when it is no longer shown. */
export class SheetFile {
  /** The sheet that is shown. */
  index: number;
  /**
   * The file was opened again in another worker, which knows nothing of the
   * looks and pictures that the page has; it has read all rows of the sheet.
   */
  onReopen: () => void = () => undefined;
  private reopening: Promise<void> | null = null;
  private closed = false;

  private constructor(
    private readonly id: number,
    private readonly data: ArrayBuffer,
    private readonly kind: string,
    private readonly password: string | undefined,
    /** The first sheet that is shown. */
    readonly opened: OpenedWorkbook,
  ) {
    this.index = opened.page.index;
  }

  /**
   * Open a file. `data` is kept, also for the download button: the worker gets
   * a copy. Abort `signal` when the file is no longer wanted before it is open.
   */
  static async open(
    data: ArrayBuffer,
    kind: string,
    page: number,
    password?: string,
    signal?: AbortSignal,
  ): Promise<SheetFile> {
    const id = nextFile++;
    const attempt = () => openInEngine(id, data, kind, Math.max(1, page) - 1, password, signal);
    try {
      const opened = await attempt().catch((error: unknown) => {
        if (isInterrupted(error)) return attempt();
        throw error;
      });
      return new SheetFile(id, data, kind, password, opened);
    } catch (error) {
      if (signal?.aborted) closeInEngine(id);
      throw error;
    }
  }

  /**
   * Call the engine about this file, and open the file again if its worker was
   * replaced, now or before. The arguments are asked for anew after that.
   */
  async call<M extends FileMethod>(
    method: M,
    args: () => [...FileArgs[M]],
    options?: CallOptions,
  ): Promise<Awaited<ReturnType<SheetApi[M]>>> {
    const attempt = () => host.call(method, [this.id, ...args()] as unknown as Parameters<SheetApi[M]>, options);
    await this.reopening;
    try {
      return await attempt();
    } catch (error) {
      const isGone = isInterrupted(error) || (error instanceof EngineError && error.code === 'closed');
      if (!isGone || this.closed) throw error;
      await this.reopen();
      return attempt();
    }
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    closeInEngine(this.id);
  }

  private reopen(): Promise<void> {
    this.reopening ??= this.readAgain().finally(() => {
      this.reopening = null;
      if (this.closed) closeInEngine(this.id);
    });
    return this.reopening;
  }

  private async readAgain(): Promise<void> {
    const { page } = await openInEngine(this.id, this.data, this.kind, this.index, this.password);
    let isComplete = page.head.complete;
    while (!isComplete && !this.closed) isComplete = !!(await host.call('more', [this.id, page.index])).page;
    if (!this.closed) this.onReopen();
  }
}

function openInEngine(
  id: number,
  data: ArrayBuffer,
  kind: string,
  sheet: number,
  password?: string,
  signal?: AbortSignal,
) {
  const copy = data.slice(0);
  return host.call('open', [id, copy, kind, sheet, windowSize(), password], { transfer: [copy], signal });
}

/** A file on its way to be open. */
export interface SheetOpening {
  file: Promise<SheetFile>;
  /** Not wanted any more: closes the file, also when it is open already. */
  drop: () => void;
}

function openSheet(data: ArrayBuffer, kind: string, page: number, password?: string): SheetOpening {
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
export function takeSheetRead(data: ArrayBuffer, kind: string, page: number, password?: string): SheetOpening {
  const opening = (password === undefined && started.get(data)) || openSheet(data, kind, page, password);
  started.delete(data);
  return opening;
}
