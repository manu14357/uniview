import { linksOf, paintList, picturesOf, PictureStore, textOf, type DisplayList } from '../office/painter';
import type { DrawArea, PagedSource, PageSize } from '../pages/types';
import { type CallOptions, EngineError, EngineHost } from '../shared/engineHost';
import { slidesEngineUrl } from './engineUrl';
import type { OpenedSlides, SlidesApi } from './protocol';

const host = new EngineHost<SlidesApi>(
  () => new Worker(new URL('./slides.worker.ts', import.meta.url), { type: 'module' }),
  slidesEngineUrl,
);

/** Start the worker and the engine, so that a file only has to be read. */
export const prepareSlidesEngine = () => host.prepare();

/**
 * The page numbers the files, not the worker: a worker that had to be replaced
 * would give the same numbers to other files.
 */
let nextFile = 1;

const closeInEngine = (id: number) => void host.call('close', [id]).catch(() => undefined); // gone with its worker

/** Slides that are kept ready to be painted again at another size. */
const KEPT = 60;

/** An open presentation. Close it when it is no longer shown. */
export class SlidesFile implements PagedSource {
  readonly pages: PageSize[];
  private readonly lists = new Map<number, Promise<DisplayList>>();
  private readonly pictures: PictureStore;
  private reopening: Promise<unknown> | null = null;
  private closed = false;

  private constructor(
    private readonly id: number,
    private readonly data: ArrayBuffer,
    private readonly password: string | undefined,
    private readonly opened: OpenedSlides,
  ) {
    const { slides, width, height } = opened;
    this.pages = Array.from({ length: slides }, () => ({ width, height }));
    this.pictures = new PictureStore((picture) => this.call('picture', [picture], { priority: 1 }));
  }

  /**
   * Open a file. `data` is kept: the worker gets a copy. Abort `signal` when
   * the file is no longer wanted before it is open.
   */
  static async open(data: ArrayBuffer, password?: string, signal?: AbortSignal): Promise<SlidesFile> {
    const id = nextFile++;
    try {
      return new SlidesFile(id, data, password, await openInEngine(id, data, password, signal));
    } catch (error) {
      if (signal?.aborted) closeInEngine(id);
      throw error;
    }
  }

  get title() {
    return this.opened.title;
  }
  get author() {
    return this.opened.author;
  }

  /**
   * Paint a slide. Its text and shapes do not wait for its pictures, which
   * may take a while to decode.
   */
  async draw(
    index: number,
    canvas: HTMLCanvasElement,
    { scale, left, top }: DrawArea,
    signal: AbortSignal,
  ): Promise<void> {
    const list = await this.list(index, signal);
    if (signal.aborted) return;
    const context = canvas.getContext('2d');
    if (!context) throw new Error('The browser is out of memory for pictures.');
    const paint = () => {
      context.setTransform(scale, 0, 0, scale, -left, -top);
      paintList(context, list, this.pictures);
    };
    const needs = picturesOf(list);
    if (!this.pictures.has(needs, scale)) {
      const loading = this.pictures.load(needs, scale);
      // Pictures that come at once save painting twice.
      const isQuick = await Promise.race([loading.then(() => true), soon().then(() => false)]);
      if (signal.aborted) return;
      if (!isQuick) paint();
      await loading;
      if (signal.aborted) return;
    }
    paint();
  }

  async text(index: number, signal: AbortSignal) {
    return textOf(await this.list(index, signal));
  }

  async links(index: number, signal: AbortSignal) {
    return linksOf(await this.list(index, signal));
  }

  /** What the speaker wrote about a slide. */
  notes(index: number, signal?: AbortSignal) {
    return this.call('notes', [index], { signal });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    this.pictures.close();
    this.lists.clear();
    closeInEngine(this.id);
  }

  private list(index: number, signal: AbortSignal): Promise<DisplayList> {
    const known = this.lists.get(index);
    this.lists.delete(index);
    const list = known ?? this.call('slide', [index], { signal, priority: 2 });
    this.lists.set(index, list); // the last one is the one used last
    if (!known) {
      list.catch(() => {
        if (this.lists.get(index) === list) this.lists.delete(index);
      });
      if (this.lists.size > KEPT) this.lists.delete(this.lists.keys().next().value!);
    }
    // Another caller may have given up the call that this one waits for.
    return list.catch((error: unknown) => {
      if (known && !signal.aborted && error instanceof DOMException) return this.list(index, signal);
      throw error;
    });
  }

  /** Call the engine about this file, and open the file again if its worker was replaced, now or before. */
  private async call<M extends 'slide' | 'picture' | 'notes'>(
    method: M,
    args: Parameters<SlidesApi[M]> extends [number, ...infer Rest] ? Rest : never,
    options: CallOptions,
  ): Promise<ReturnType<SlidesApi[M]>> {
    const attempt = () =>
      host.call(
        method,
        [this.id, ...args] as unknown as Parameters<SlidesApi[M]>,
        options,
      ) as Promise<ReturnType<SlidesApi[M]>>;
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
    this.reopening ??= openInEngine(this.id, this.data, this.password).finally(() => {
      this.reopening = null;
      if (this.closed) closeInEngine(this.id);
    });
    return this.reopening;
  }
}

/** Another file may stop the engine while this one opens, so it gets a second chance. */
async function openInEngine(id: number, data: ArrayBuffer, password?: string, signal?: AbortSignal): Promise<OpenedSlides> {
  const attempt = () => host.call('open', [id, data.slice(0), password], { signal });
  try {
    return await attempt();
  } catch (error) {
    if (error instanceof EngineError && error.restarted) return attempt();
    throw error;
  }
}

/** A file on its way to be open. */
export interface SlidesOpening {
  file: Promise<SlidesFile>;
  /** Not wanted any more: closes the file, also when it is open already. */
  drop: () => void;
}

export function openSlides(data: ArrayBuffer, password?: string): SlidesOpening {
  const controller = new AbortController();
  const file = SlidesFile.open(data, password, controller.signal);
  const drop = () => {
    controller.abort();
    file.then(
      (opened) => opened.close(),
      () => undefined,
    );
  };
  return { file, drop };
}

/** Long enough for a small picture, too short to be noticed. */
const soon = () => new Promise<void>((resolve) => setTimeout(resolve, 30));
