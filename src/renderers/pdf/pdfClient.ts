import type { PagedSource } from '../pages/types';
import { type CallOptions, EngineError, EngineHost } from '../shared/engineHost';
import { pdfEngineUrl } from './engineUrl';
import type { OpenedPdf, PdfApi } from './protocol';

const host = new EngineHost<PdfApi>(
  () => new Worker(new URL('./pdf.worker.ts', import.meta.url), { type: 'module' }),
  pdfEngineUrl,
);

/** Start the worker and the PDF engine, so that a file only has to be read. */
export const preparePdfEngine = () => host.prepare();

/**
 * The page numbers the files, not the worker: a worker that had to be replaced
 * would give the same numbers to other files.
 */
let nextFile = 1;

const closeInEngine = (id: number) => void host.call('close', [id]).catch(() => undefined); // gone with its worker

/** An open PDF file. Close it when it is no longer shown. */
export class PdfFile implements PagedSource {
  private reopening: Promise<unknown> | null = null;
  private closed = false;

  private constructor(
    private readonly id: number,
    private readonly data: ArrayBuffer,
    private readonly password: string,
    private readonly opened: OpenedPdf,
  ) {}

  /**
   * Open a file. `data` is kept: the worker gets a copy. Abort `signal` when
   * the file is no longer wanted before it is open.
   */
  static async open(data: ArrayBuffer, password = '', signal?: AbortSignal): Promise<PdfFile> {
    const id = nextFile++;
    const attempt = () => host.call('open', [id, data.slice(0), password], { signal });
    try {
      // Another file may have stopped the engine meanwhile; this one gets a second chance.
      const opened = await attempt().catch((error: unknown) => {
        if (error instanceof EngineError && error.restarted) return attempt();
        throw error;
      });
      return new PdfFile(id, data, password, opened);
    } catch (error) {
      if (signal?.aborted) closeInEngine(id);
      throw error;
    }
  }

  get pages() {
    return this.opened.pages;
  }
  get title() {
    return this.opened.title;
  }
  get author() {
    return this.opened.author;
  }

  async draw(
    ...[index, canvas, area, signal]: Parameters<PagedSource['draw']>
  ): Promise<void> {
    const { width, height } = canvas;
    const pixels = await this.call('draw', [index, area, width, height], { signal, priority: 2 });
    if (signal.aborted) return;
    const context = canvas.getContext('2d');
    if (!context) throw new Error('The browser is out of memory for pictures.');
    context.putImageData(new ImageData(pixels, width, height), 0, 0);
  }

  text(index: number, signal: AbortSignal) {
    return this.call('text', [index], { signal });
  }

  links(index: number, signal: AbortSignal) {
    return this.call('links', [index], { signal });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    closeInEngine(this.id);
  }

  /** Call the engine about this file, and open the file again if its worker was replaced, now or before. */
  private async call<M extends 'draw' | 'text' | 'links'>(
    method: M,
    args: Parameters<PdfApi[M]> extends [number, ...infer Rest] ? Rest : never,
    options: CallOptions,
  ): Promise<ReturnType<PdfApi[M]>> {
    const attempt = () =>
      host.call(method, [this.id, ...args] as unknown as Parameters<PdfApi[M]>, options) as Promise<
        ReturnType<PdfApi[M]>
      >;
    await this.reopening;
    try {
      return await attempt();
    } catch (error) {
      const isGone = error instanceof EngineError && (error.restarted || error.code === 'closed');
      if (!isGone || this.closed || options.signal?.aborted) throw error;
      await this.reopen();
      return attempt();
    }
  }

  private reopen(): Promise<unknown> {
    this.reopening ??= host.call('open', [this.id, this.data.slice(0), this.password]).finally(() => {
      this.reopening = null;
      if (this.closed) closeInEngine(this.id);
    });
    return this.reopening;
  }
}

/** A file on its way to be open. */
export interface PdfOpening {
  file: Promise<PdfFile>;
  /** Not wanted any more: closes the file, also when it is open already. */
  drop: () => void;
}

export function openPdf(data: ArrayBuffer, password = ''): PdfOpening {
  const controller = new AbortController();
  const file = PdfFile.open(data, password, controller.signal);
  const drop = () => {
    controller.abort();
    file.then(
      (opened) => opened.close(),
      () => undefined,
    );
  };
  return { file, drop };
}
