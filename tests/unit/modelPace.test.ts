import { describe, expect, it } from 'vitest';
import { Pace, SIMPLEST } from '../../src/renderers/model/shared/pace';

const FRAME = 1000 / 60;

/**
 * Moves the model for `frames` frames. In the simplest way it costs `cost`
 * divided by how coarse it is, and the GPU does `speed` per millisecond.
 * Gives how coarse each picture was.
 */
function turn(pace: Pace, from: number, frames: number, cost: number | ((i: number) => number), speed = 1000): number[] {
  let free = from;
  const clock = { now: from };
  const coarse: number[] = [];
  for (let i = 0; i < frames; i++, clock.now += FRAME) {
    pace.move(clock.now);
    pace.frame(clock.now);
    if (pace.isBusy) continue;
    const costAt = (c: number) => (typeof cost === 'number' ? cost : cost(i)) / c;
    pace.choose(costAt);
    free = Math.max(free, clock.now) + costAt(pace.coarse) / speed;
    const done = free;
    pace.sent(clock.now, costAt(pace.coarse), () => clock.now >= done);
    coarse.push(pace.coarse);
  }
  clock.now += 1e6;
  return coarse;
}
const rest = (pace: Pace, now: number) => expect(pace.frame(now)).toBe(false);

describe('how a large 3D model is drawn while it moves', () => {
  it('is as at rest while the pictures come in time', () => {
    expect(new Set(turn(new Pace(), 1000, 200, 15_000))).toEqual(new Set([1]));
  });

  it('is so as well when the page stalls, or one picture takes long', () => {
    const pace = new Pace();
    for (let now = 1000; now < 4000; now += 200) {
      pace.move(now);
      pace.frame(now);
      pace.sent(now, 100, () => true);
    }
    let isDone = false;
    pace.sent(4000, 100, () => isDone);
    pace.frame(4100);
    isDone = true;
    pace.frame(4116);
    pace.choose(() => 100);
    expect(pace.coarse).toBe(1);
  });

  it('gets simpler until the pictures come in time, and nothing comes back during the movement', () => {
    const slow = turn(new Pace(), 1000, 300, (i) => (i < 200 ? 40_000 : 1000));
    expect(slow.slice(0, 3)).toEqual([1, 1, 1]);
    expect(40_000 / slow.at(-1)!).toBeLessThan(17_000);
    expect(slow).toEqual([...slow].sort((a, b) => a - b));
  });

  it('knows from the last movement what comes in time', () => {
    const pace = new Pace();
    const { length, [length - 1]: before } = turn(pace, 1000, 300, 40_000);
    rest(pace, 10_000);
    const next = turn(pace, 11_000, 60, 40_000);
    expect(40_000 / next[0]).toBeLessThan(17_000);
    expect(next[0]).toBeLessThanOrEqual(before);
    rest(pace, 20_000);
    // Less of the model is in the view: there is time for all of it.
    expect(turn(pace, 21_000, 5, 9000)[0]).toBe(1);
  });

  it('knows from the picture at rest what comes in time', () => {
    const pace = new Pace();
    pace.expect(Infinity);
    pace.expect(10_000);
    expect(20_000 / turn(pace, 1000, 5, 20_000)[0]).toBeLessThanOrEqual(10_000);
  });

  it('tries more again once there is time', () => {
    const pace = new Pace();
    pace.expect(5000);
    const first = turn(pace, 1000, 20, 15_000)[0];
    let next = first;
    for (let i = 1; i < 4; i++) {
      rest(pace, i * 10_000);
      [next] = turn(pace, i * 10_000 + 1000, 20, 15_000);
    }
    expect(next).toBeLessThan(first);
  });

  it('is no simpler than helps', () => {
    const pace = new Pace();
    pace.expect(1000);
    pace.move(1000);
    pace.choose((coarse) => (coarse < 2 ? 9000 : 5000 - coarse));
    expect(pace.coarse).toBe(2.25);
  });

  it('leaves out small parts only when pictures are still very slow without that', () => {
    const [slow, slower] = [new Pace(), new Pace()];
    turn(slow, 1000, 400, 300_000);
    expect(slow.coarse).toBeLessThanOrEqual(SIMPLEST);
    turn(slower, 1000, 2000, 1_000_000);
    expect(slower.coarse).toBeGreaterThan(2 * SIMPLEST);
  });

  it('has no more than two pictures under way', () => {
    const pace = new Pace();
    pace.move(1000);
    pace.sent(1000, 1, () => false);
    expect(pace.isBusy).toBe(false);
    pace.sent(1016, 1, () => false);
    expect(pace.isBusy).toBe(true);
    rest(pace, 1400);
    expect(pace.isBusy).toBe(false); // whatever became of them
  });

  it('is still a movement when a frame takes longer than a pause', () => {
    const pace = new Pace();
    for (let now = 1000; now < 5000; now += 900) {
      pace.move(now);
      pace.frame(now);
    }
    expect(pace.isMoving).toBe(true);
  });
});
