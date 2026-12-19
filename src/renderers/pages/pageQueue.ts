/** What a page has to do, the most urgent first. */
export enum Work {
  Draw,
  /** The visible part of a large page. */
  Part,
  Text,
}

interface Job {
  index: number;
  work: Work;
  run: () => Promise<void>;
  signal: AbortSignal;
}

/** Two at a time: one is worked on while the next one is already on its way to the worker. */
const AT_ONCE = 2;

/**
 * Orders the work of all pages: what is on screen first, then the pages next to
 * it. The order is decided when a job starts, since the reader goes on
 * scrolling; jobs given up before that never start.
 */
export class PageQueue {
  private waiting: Job[] = [];
  private running = 0;
  private scheduled = false;

  /** `distance`: 0 for a page on screen, then how many pages away it is. */
  constructor(private readonly distance: (index: number) => number) {}

  add(job: Job): void {
    this.waiting.push(job);
    this.schedule();
  }

  /** After the current task, so that all the pages of one render are compared. */
  private schedule() {
    if (this.scheduled) return;
    this.scheduled = true;
    queueMicrotask(() => {
      this.scheduled = false;
      this.start();
    });
  }

  private rank(job: Job): number {
    const distance = this.distance(job.index);
    return distance === 0 ? job.work : 10 + distance * 3 + job.work;
  }

  private start() {
    this.waiting = this.waiting.filter((job) => !job.signal.aborted);
    while (this.running < AT_ONCE && this.waiting.length) {
      let next = 0;
      for (let i = 1; i < this.waiting.length; i++) {
        if (this.rank(this.waiting[i]) < this.rank(this.waiting[next])) next = i;
      }
      const [job] = this.waiting.splice(next, 1);
      this.running++;
      let done = false;
      const finish = () => {
        if (done) return;
        done = true;
        job.signal.removeEventListener('abort', finish);
        this.running--;
        this.schedule();
      };
      // A job given up makes room at once, also when it goes on for a while.
      job.signal.addEventListener('abort', finish, { once: true });
      job.run().then(finish, finish);
    }
  }
}
