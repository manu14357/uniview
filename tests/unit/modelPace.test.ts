import { describe, expect, it } from 'vitest';
import { Pace } from '../../src/renderers/model/shared/pace';

/** Moves the model in `count` frames of `ms` each, and gives what was left out in each. */
function turn(pace: Pace, from: number, count: number, ms: number): number[] {
  return Array.from({ length: count }, (_, i) => {
    const now = from + i * ms;
    pace.move(now);
    pace.frame(now);
    return pace.coarse;
  });
}
const rest = (pace: Pace, now: number) => expect(pace.frame(now)).toBe(false);

describe('what a moving 3D model shows', () => {
  it('is everything, also when frames take a while', () => {
    expect(new Set(turn(new Pace(), 1000, 200, 220))).toEqual(new Set([1]));
  });

  it('is everything when the wheel turns now and then, or the page stalls once', () => {
    const pace = new Pace();
    for (let tick = 0; tick < 20; tick++) {
      const at = 1000 + tick * 250;
      pace.move(at);
      for (let now = at; now < at + 250; now += 16) pace.frame(now);
    }
    pace.frame(6300);
    expect(pace.coarse).toBe(1);
  });

  it('gets less only while frames are too slow, and nothing comes back during the movement', () => {
    const pace = new Pace();
    const slow = turn(pace, 1000, 12, 300);
    expect(slow[2]).toBe(1);
    expect(slow.at(-1)).toBeGreaterThan(1);
    const fast = turn(pace, 1000 + 12 * 300, 100, 16);
    expect(new Set(fast).size).toBe(1);
    expect([...slow, ...fast]).toEqual([...slow, ...fast].sort((a, b) => a - b));
  });

  it('is still a movement when a frame takes longer than a pause', () => {
    const pace = new Pace();
    turn(pace, 1000, 4, 900);
    expect(pace.isMoving).toBe(true);
    expect(pace.coarse).toBe(2);
  });

  it('is more again in later movements once there is time', () => {
    const pace = new Pace();
    turn(pace, 1000, 7, 300);
    expect(pace.coarse).toBe(4);
    rest(pace, 10_000);
    turn(pace, 11_000, 5, 16); // the one before was slow: starts with what that ended with
    expect(pace.coarse).toBe(4);
    rest(pace, 20_000);
    turn(pace, 21_000, 5, 16);
    expect(pace.coarse).toBe(2);
    rest(pace, 30_000);
    turn(pace, 31_000, 5, 16);
    expect(pace.coarse).toBe(1);
  });
});
