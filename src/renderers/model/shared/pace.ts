/** A model that has not moved for so long is at rest. */
const STILL_MS = 300;
/** Slower frames than this make a model hard to turn. */
const SLOW_FRAME_MS = 250;
/** So many in a row, as a single one can have another cause. */
const SLOW_FRAMES = 3;
const MOST = 16;

/**
 * How much is left out of a large model while the user moves it: nothing,
 * unless frames stay too slow. What is left out stays out until the model is
 * at rest, so that no part comes and goes during a movement.
 */
export class Pace {
  /** How many times larger than at rest a part has to be to be drawn. */
  coarse = 1;
  isMoving = false;
  private lastMove = 0;
  private lastFrame = 0;
  private slow = 0;
  private hadTime = true;

  /** The user moves the model. True for the first of these moves. */
  move(now: number): boolean {
    this.lastMove = now;
    if (this.isMoving) return false;
    this.isMoving = true;
    // The last movement went well: perhaps more can be drawn, such as after zooming in.
    if (this.hadTime) this.coarse = Math.max(1, this.coarse / 2);
    this.hadTime = true;
    this.lastFrame = this.slow = 0;
    return true;
  }

  /** Called in each frame of a movement. False once the model is at rest. */
  frame(now: number): boolean {
    if (now - this.lastMove > STILL_MS) return (this.isMoving = false);
    const took = this.lastFrame ? now - this.lastFrame : 0;
    this.lastFrame = now;
    if (took > SLOW_FRAME_MS / 2) this.hadTime = false;
    this.slow = took > SLOW_FRAME_MS ? this.slow + 1 : 0;
    if (this.slow === SLOW_FRAMES) {
      this.coarse = Math.min(this.coarse * 2, MOST);
      this.slow = 0;
    }
    return true;
  }
}
