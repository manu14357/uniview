import { linksOf, paintList, picturesOf, PictureStore, textOf, type DisplayList } from '../office/painter';
import type { DrawArea, PagedSource, PageSize } from '../pages/types';
import { type CallOptions, EngineError, EngineHost } from '../shared/engineHost';
import { wordEngineUrl } from './engineUrl';
import type { OpenedWord, WordApi, WordPages } from './protocol';

const host = new EngineHost<WordApi>(
  () => new Worker(new URL('./word.worker.ts', import.meta.url), { type: 'module' }),
  wordEngineUrl,
);

/** Start the worker and the engine, so that a file only has to be read. */
export const prepareWordEngine = () => host.prepare();

/** Pages that are kept ready to be painted again at another size. */
const KEPT = 40;

/** How long the worker lays out pages before it looks whether a page has to be drawn. */
const STEP_MS = 12;

/** How often the view hears about new pages of a long document. */
const REPORT_MS = 150;

/** The pages of a document as far as they are known. A new object whenever something changed. */
export interface KnownPages {
  pages: readonly PageSize[];
  complete: boolean;
}

/** An open document. Close it when it is no longer shown. */
export class WordFile implements PagedSource {
  known: KnownPages;
  private readonly sizes: PageSize[] = [];
  private readonly listeners = new Set<() => void>();
  private readonly lists = new Map<string, Promise<DisplayList>>();
  private readonly pictures: PictureStore;
  private reopening: Promise<void> | null = null;
  private closed = false;

  private constructor(
    private readonly data: ArrayBuffer,
    private readonly password: string | undefined,
    private opened: OpenedWord,
  ) {
    this.pictures = new PictureStore((picture) => this.call('picture', [picture], { priority: 1 }));
    this.take(opened.pages);
    this.known = { pages: this.sizes.slice(), complete: opened.pages.complete };
    if (!opened.pages.complete) void this.layOutRest();
  }

  /**
   * Open a file. `data` is kept: the worker gets a copy. The pages after the
   * first ones come later: see {@link subscribe}.
   */
  static async open(data: ArrayBuffer, password?: string): Promise<WordFile> {
    return new WordFile(data, password, await host.call('open', [data.slice(0), password]));
  }

  get title() {
    return this.opened.title;
  }
  get author() {
    return this.opened.author;
  }
  get savedPages() {
    return this.opened.savedPages;
  }

  /** Calls `listener` whenever {@link known} has changed. */
  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  readonly getKnown = () => this.known;

  private take({ first, sizes }: WordPages) {
    for (let at = 0; at < sizes.length; at += 3) {
      const index = first + at / 3;
      const version = sizes[at + 2];
      if (this.sizes[index]?.version === version) continue;
      this.sizes[index] = { width: sizes[at], height: sizes[at + 1], version };
    }
  }

  private async layOutRest() {
    let reported = performance.now();
    let complete = false;
    while (!complete && !this.closed) {
      let step: WordPages;
      try {
        step = await this.call('layout', [this.sizes.length, STEP_MS], {});
      } catch {
        // What is there can still be read; the view must not wait for more.
        step = { first: this.sizes.length, sizes: new Float32Array(), complete: true };
      }
      if (this.closed) return;
      this.take(step);
      complete = step.complete;
      if (!complete && performance.now() - reported < REPORT_MS) continue;
      reported = performance.now();
      this.known = { pages: this.sizes.slice(), complete };
      this.listeners.forEach((listener) => listener());
    }
  }

  /**
   * Paint a page. Its text does not wait for its pictures, which may take a
   * while to decode.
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

  close() {
    if (this.closed) return;
    this.closed = true;
    this.listeners.clear();
    this.pictures.close();
    this.lists.clear();
    host.call('close', [this.opened.id]).catch(() => undefined); // gone with its worker
  }

  private list(index: number, signal: AbortSignal): Promise<DisplayList> {
    const key = `${index}/${this.sizes[index]?.version ?? 0}`;
    const known = this.lists.get(key);
    this.lists.delete(key);
    const list = known ?? this.call('draw', [index], { signal, priority: 2 });
    this.lists.set(key, list); // the last one is the one used last
    if (!known) {
      list.catch(() => {
        if (this.lists.get(key) === list) this.lists.delete(key);
      });
      if (this.lists.size > KEPT) this.lists.delete(this.lists.keys().next().value!);
    }
    // Another caller may have given up the call that this one waits for.
    return list.catch((error: unknown) => {
      if (known && !signal.aborted && error instanceof DOMException) return this.list(index, signal);
      throw error;
    });
  }

  /** Call the engine about this file, and open the file again if its worker was replaced. */
  private async call<M extends 'layout' | 'draw' | 'picture'>(
    method: M,
    args: Parameters<WordApi[M]> extends [number, ...infer Rest] ? Rest : never,
    options: CallOptions,
  ): Promise<ReturnType<WordApi[M]>> {
    const attempt = () =>
      host.call(
        method,
        [this.opened.id, ...args] as unknown as Parameters<WordApi[M]>,
        options,
      ) as Promise<ReturnType<WordApi[M]>>;
    await this.reopening;
    try {
      return await attempt();
    } catch (error) {
      const gone = error instanceof EngineError && error.restarted;
      if (!gone || this.closed || options.signal?.aborted) throw error;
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

/** Long enough for a small picture, too short to be noticed. */
const soon = () => new Promise<void>((resolve) => setTimeout(resolve, 30));
