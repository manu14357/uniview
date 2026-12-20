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

/**
 * The page numbers the files, not the worker: a worker that had to be replaced
 * would give the same numbers to other files.
 */
let nextFile = 1;

const closeInEngine = (id: number) => void host.call('close', [id]).catch(() => undefined); // gone with its worker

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
  private pictures = this.newPictures();
  private reopening: Promise<void> | null = null;
  private closed = false;
  /** The engine has laid out all pages. */
  private laidOut = false;

  private constructor(
    private readonly id: number,
    private readonly data: ArrayBuffer,
    private readonly password: string | undefined,
    private readonly opened: OpenedWord,
    first: Promise<DisplayList>,
  ) {
    this.take(opened.pages);
    const key = this.keyOf(0);
    this.lists.set(key, first);
    this.forgetFailed(key, first);
    this.known = { pages: this.sizes.slice(), complete: opened.pages.complete };
    // The pictures of the first page are asked for as soon as it is there, and go first.
    if (!opened.pages.complete) first.catch(() => undefined).then(nextTask).then(() => this.layOutRest());
  }

  /**
   * Open a file. `data` is kept: the worker gets a copy. The pages after the
   * first ones come later: see {@link subscribe}. Abort `signal` when the file
   * is no longer wanted before it is open.
   */
  static async open(data: ArrayBuffer, password?: string, signal?: AbortSignal): Promise<WordFile> {
    const id = nextFile++;
    const attempt = () => host.call('open', [id, data.slice(0), password], { signal });
    try {
      // Another file may have stopped the engine meanwhile; this one gets a second chance.
      const opening = attempt();
      // Sent right behind: the worker does not wait for the page in between.
      const first = host.call('draw', [id, 0], { signal, priority: 2 });
      first.catch(() => undefined); // asked for again when the view needs it
      const opened = await opening.catch((error: unknown) => {
        if (error instanceof EngineError && error.restarted) return attempt();
        throw error;
      });
      return new WordFile(id, data, password, opened, first);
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
  get savedPages() {
    return this.opened.savedPages;
  }

  /** Calls `listener` whenever {@link known} has changed. */
  readonly subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  readonly getKnown = () => this.known;

  private take({ first, sizes, complete }: WordPages) {
    this.laidOut ||= complete;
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
        step = { first: this.sizes.length, sizes: new Float32Array(), complete: false };
        complete = true;
      }
      if (this.closed) return;
      this.take(step);
      complete ||= step.complete;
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
  draw(index: number, canvas: HTMLCanvasElement, area: DrawArea, signal: AbortSignal): Promise<void> {
    return this.paint(index, canvas, area, signal, true);
  }

  private async paint(
    index: number,
    canvas: HTMLCanvasElement,
    area: DrawArea,
    signal: AbortSignal,
    mayRepeat: boolean,
  ): Promise<void> {
    const list = await this.list(index, signal);
    if (signal.aborted) return;
    const context = canvas.getContext('2d');
    if (!context) throw new Error('The browser is out of memory for pictures.');
    const { pictures } = this;
    const { scale, left, top } = area;
    const paint = () => {
      context.setTransform(scale, 0, 0, scale, -left, -top);
      paintList(context, list, pictures);
    };
    const needs = picturesOf(list);
    if (!pictures.has(needs, scale)) {
      const loading = pictures.load(needs, scale);
      // Pictures that come at once save painting twice.
      const isQuick = await Promise.race([loading.then(() => true), soon().then(() => false)]);
      if (signal.aborted) return;
      if (!isQuick) paint();
      await loading;
      if (signal.aborted) return;
      // The file was opened again, and its pictures have other numbers now.
      if (pictures !== this.pictures && mayRepeat) return this.paint(index, canvas, area, signal, false);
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
    closeInEngine(this.id);
  }

  private keyOf(index: number) {
    return `${index}/${this.sizes[index]?.version ?? 0}`;
  }

  private list(index: number, signal: AbortSignal): Promise<DisplayList> {
    const key = this.keyOf(index);
    const known = this.lists.get(key);
    this.lists.delete(key);
    const list = known ?? this.call('draw', [index], { signal, priority: 2 });
    this.lists.set(key, list); // the last one is the one used last
    if (!known) {
      this.forgetFailed(key, list);
      if (this.lists.size > KEPT) this.lists.delete(this.lists.keys().next().value!);
    }
    // The call that this one waits for may have been given up, or went down with the engine.
    return list.catch((error: unknown) => {
      if (known && !signal.aborted && this.lists.get(key) !== known) return this.list(index, signal);
      throw error;
    });
  }

  private forgetFailed(key: string, list: Promise<DisplayList>) {
    list.catch(() => {
      if (this.lists.get(key) === list) this.lists.delete(key);
    });
  }

  /** The engine numbers the pictures of a file in the order in which it draws them. */
  private newPictures(): PictureStore {
    const store: PictureStore = new PictureStore((picture) =>
      this.call('picture', [picture], { priority: 1 }, () => store === this.pictures),
    );
    return store;
  }

  /**
   * Call the engine about this file, and open the file again if its worker was
   * replaced, now or before. `isValid` tells whether the call still makes sense then.
   */
  private async call<M extends 'layout' | 'draw' | 'picture'>(
    method: M,
    args: Parameters<WordApi[M]> extends [number, ...infer Rest] ? Rest : never,
    options: CallOptions,
    isValid = () => true,
  ): Promise<ReturnType<WordApi[M]>> {
    const attempt = () =>
      host.call(
        method,
        [this.id, ...args] as unknown as Parameters<WordApi[M]>,
        options,
      ) as Promise<ReturnType<WordApi[M]>>;
    await this.reopening;
    if (!isValid()) throw new Error('The file was opened again.');
    try {
      return await attempt();
    } catch (error) {
      const isGone = error instanceof EngineError && (error.restarted || error.code === 'closed');
      if (!isGone || this.closed || options.signal?.aborted) throw error;
      await this.reopen();
      if (!isValid()) throw error;
      return attempt();
    }
  }

  private reopen(): Promise<void> {
    this.reopening ??= this.openAgain().finally(() => {
      this.reopening = null;
      if (this.closed) closeInEngine(this.id);
    });
    return this.reopening;
  }

  private async openAgain() {
    await host.call('open', [this.id, this.data.slice(0), this.password]);
    // Pages may say how many there are. A file whose later pages stop the engine still shows the others.
    if (this.laidOut) await host.call('layout', [this.id, 0, Infinity]);
    this.lists.clear();
    this.pictures.close();
    this.pictures = this.newPictures();
  }
}

/** A file on its way to be open. */
export interface WordOpening {
  file: Promise<WordFile>;
  /** Not wanted any more: closes the file, also when it is open already. */
  drop: () => void;
}

export function openWord(data: ArrayBuffer, password?: string): WordOpening {
  const controller = new AbortController();
  const file = WordFile.open(data, password, controller.signal);
  const drop = () => {
    controller.abort();
    file.then(
      (opened) => opened.close(),
      () => undefined,
    );
  };
  return { file, drop };
}

const nextTask = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

/** Long enough for a small picture, too short to be noticed. */
const soon = () => new Promise<void>((resolve) => setTimeout(resolve, 30));
