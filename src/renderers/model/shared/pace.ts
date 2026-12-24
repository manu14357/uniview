/** A model that has not moved for so long is at rest. */
const STILL_MS = 300;
/** A picture that the GPU needs longer for comes too late for the next frame of most screens. */
const LATE_MS = 10;
/** So many late ones in a row, as a single one can have another cause. */
const LATE_PICTURES = 3;
/** More pictures at a time would only wait for each other, and show later what the user does. */
const AT_ONCE = 2;
/** What the GPU should need for a picture. */
const GOOD_MS = 13;
/** How much simpler the model gets at a time. */
const STEP = 1.5;
/** Up to here parts only get simpler; from there on small ones are left out. */
export const SIMPLEST = 4;
const MOST = 64;
/** They are left out only if pictures without that take longer. */
const SLOW_MS = 100;
/** A picture that is simpler still is not worth it if it does not save more than this share. */
const WORTH = 0.2;

interface Picture {
  sent: number;
  cost: number;
  /** Whether the GPU has finished it. */
  isDone: () => boolean;
  isLate: boolean;
}

/**
 * How simply a large model is drawn while the user moves it, so that the
 * pictures come in time. What got simpler stays so until the model is at rest:
 * nothing comes and goes during a movement.
 */
export class Pace {
  /** 1 for a picture that looks the same as at rest. */
  coarse = 1;
  isMoving = false;
  /** The cost of a picture that the GPU can draw in time, as far as is known. */
  private affordable = Infinity;
  /** What the last picture cost. */
  private last = Infinity;
  private lastMove = 0;
  private late = 0;
  private hadTime = false;
  private limit = SIMPLEST;
  private lastDone = 0;
  private pictures: Picture[] = [];

  /** The GPU still has enough to do. */
  get isBusy(): boolean {
    return this.pictures.length >= AT_ONCE;
  }

  /** What another drawing has shown about the GPU, for the first movement. */
  expect(affordable: number): void {
    if (this.affordable === Infinity) this.affordable = affordable;
  }

  /** The user moves the model. True for the first of these moves. */
  move(now: number): boolean {
    this.lastMove = now;
    if (this.isMoving) return false;
    this.isMoving = true;
    this.coarse = 1;
    this.last = Infinity;
    this.late = 0;
    // The last movement went well: perhaps the GPU can do more.
    if (this.hadTime) this.affordable *= 1.25;
    this.hadTime = true;
    this.pictures = [];
    return true;
  }

  /** Makes the next picture so simple that it comes in time. `costAt` tells what it costs. */
  choose(costAt: (coarse: number) => number): void {
    if (this.last <= this.affordable) return; // the next one costs about the same
    if (this.coarse >= this.limit) return;
    const enough = Math.max(this.affordable, costAt(this.limit) / (1 - WORTH));
    while (this.coarse < this.limit && costAt(this.coarse) > enough) this.coarse = Math.min(this.coarse * STEP, this.limit);
  }

  /** A picture was given to the GPU. */
  sent(now: number, cost: number, isDone: Picture['isDone']): void {
    this.last = cost;
    this.pictures.push({ sent: now, cost, isDone, isLate: false });
  }

  /** Called in each frame of a movement. False once the model is at rest. */
  frame(now: number): boolean {
    while (this.pictures.length > 0 && this.pictures[0].isDone()) this.learn(this.pictures.shift()!, now);
    // Seen before it is done, and not only when the page itself was busy.
    for (const picture of this.pictures) picture.isLate ||= now - picture.sent > LATE_MS;
    if (now - this.lastMove <= STILL_MS) return true;
    this.pictures = [];
    return (this.isMoving = false);
  }

  private learn({ sent, cost, isLate }: Picture, now: number) {
    const took = now - Math.max(sent, this.lastDone);
    this.lastDone = now;
    this.late = isLate ? this.late + 1 : 0;
    if (this.late < LATE_PICTURES) return;
    this.late = 0;
    this.hadTime = false;
    this.affordable = cost * Math.min(Math.max(GOOD_MS / took, 0.4), 0.85);
    if (took > SLOW_MS && this.coarse * STEP >= this.limit) this.limit = Math.min(this.limit * 2, MOST);
  }
}
