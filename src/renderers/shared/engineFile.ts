import { isGone } from './engineHost';

/**
 * The page numbers the files, not the worker: a worker that had to be replaced
 * would give the same numbers to other files.
 */
let nextFile = 1;

interface FileCalls<Opened> {
  /** Open the file under this number, in an engine that may have lost it. */
  open: (id: number, signal?: AbortSignal) => Promise<Opened>;
  close: (id: number) => Promise<unknown>;
}

/**
 * A file that an engine keeps open. Another file can stop the engine, whose new
 * worker knows no files: then the file is opened again by itself. The engine
 * has to refuse numbers it does not know with the code `closed`.
 */
export class EngineFile<Opened> {
  private readonly id = nextFile++;
  private reopening: Promise<unknown> | null = null;
  private closed = false;

  constructor(private readonly calls: FileCalls<Opened>) {}

  /** Open it, once. Abort `signal` when it is no longer wanted before it is open. */
  async open(signal?: AbortSignal): Promise<Opened> {
    try {
      return await this.calls.open(this.id, signal).catch((error: unknown) => {
        if (!isGone(error)) throw error;
        return this.calls.open(this.id, signal);
      });
    } catch (error) {
      // The worker may have been about to open it.
      if (signal?.aborted) this.close();
      throw error;
    }
  }

  /** Ask the engine about the file. */
  async call<T>(ask: (id: number) => Promise<T>, signal?: AbortSignal): Promise<T> {
    await this.reopening;
    try {
      return await ask(this.id);
    } catch (error) {
      if (!isGone(error) || this.closed || signal?.aborted) throw error;
      await this.reopen();
      return ask(this.id);
    }
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.calls.close(this.id).catch(() => undefined); // gone with its worker
  }

  private reopen(): Promise<unknown> {
    this.reopening ??= this.calls.open(this.id).finally(() => {
      this.reopening = null;
      if (this.closed) this.calls.close(this.id).catch(() => undefined);
    });
    return this.reopening;
  }
}
