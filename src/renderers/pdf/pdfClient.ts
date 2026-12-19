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

/** An open PDF file. Close it when it is no longer shown. */
export class PdfFile implements PagedSource {
  private reopening: Promise<void> | null = null;
  private closed = false;

  private constructor(
    private readonly data: ArrayBuffer,
    private readonly password: string,
    private opened: OpenedPdf,
  ) {}

  /**
   * Open a file. `data` is kept: the worker gets a copy. When `signal` is
   * aborted, the file is closed as soon as it is open.
   */
  static async open(data: ArrayBuffer, password = '', signal?: AbortSignal): Promise<PdfFile> {
    const opening = host.call('open', [data.slice(0), password]);
    const file = new PdfFile(data, password, await opening);
    if (signal?.aborted) {
      file.close();
      throw new DOMException('The file was closed.', 'AbortError');
    }
    return file;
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
    host.call('close', [this.opened.id]).catch(() => undefined); // gone with its worker
  }

  /** Call the engine about this file, and open the file again if its worker was replaced. */
  private async call<M extends 'draw' | 'text' | 'links'>(
    method: M,
    args: Parameters<PdfApi[M]> extends [number, ...infer Rest] ? Rest : never,
    options: CallOptions,
  ): Promise<ReturnType<PdfApi[M]>> {
    const attempt = () =>
      host.call(method, [this.opened.id, ...args] as unknown as Parameters<PdfApi[M]>, options) as Promise<
        ReturnType<PdfApi[M]>
      >;
    await this.reopening;
    try {
      return await attempt();
    } catch (error) {
      if (!(error instanceof EngineError && error.restarted) || this.closed || options.signal?.aborted) throw error;
      await this.reopen();
      return attempt();
    }
  }

  private reopen(): Promise<void> {
    this.reopening ??= host
      .call('open', [this.data.slice(0), this.password])
      .then((opened) => {
        this.opened = opened;
        if (this.closed) host.call('close', [opened.id]).catch(() => undefined);
      })
      .finally(() => {
        this.reopening = null;
      });
    return this.reopening;
  }
}
