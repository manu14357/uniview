import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { formatDate, formatLeft, formatMs, formatSize, formatSpeed, plural } from '../../desktop/src/state/formats';

describe('numbers in words', () => {
  it('writes sizes', () => {
    expect([0, 999, 1500, 999_499, 999_950, 48_000_000, 1.47e9, 1.5e15].map((bytes) => formatSize(bytes))).toEqual(['0 B', '999 B', '1.5 KB', '999 KB', '1.0 MB', '48 MB', '1.5 GB', '1,500 TB']);
    expect([0, 1, 1000, 1_234_567].map((bytes) => formatSize(bytes, 'kb'))).toEqual(['0 KB', '1 KB', '1 KB', '1,235 KB']);
    expect(formatSize(1_234_567, 'bytes')).toBe('1,234,567 B');
  });
  it('writes how long something took', () => {
    expect([0, 0.84, 9.97, 12.4, 1240, 9999.4, 9999.6, 12_400].map(formatMs)).toEqual(['0 ms', '0.8 ms', '10 ms', '12 ms', '1,240 ms', '9,999 ms', '10.0 s', '12.4 s']);
  });
  it('writes how long it will still take', () => {
    expect([0, 11_200, 60_000, 200_000, 3_600_000, 4_800_000, NaN, Infinity, -1].map(formatLeft)).toEqual(['1 s', '12 s', '1 min', '3 min', '1 h', '1 h 20 min', '', '', '']);
  });
  it('writes speeds and counts', () => {
    expect(formatSpeed(410_000_000.4)).toBe('410 MB/s');
    expect(formatSpeed(0)).toBe('0 B/s');
    expect([plural(0, 'file'), plural(1, 'file'), plural(1240, 'file'), plural(2, 'copy', 'copies')]).toEqual(['0 files', '1 file', '1,240 files', '2 copies']);
  });
});

describe('dates in words', () => {
  beforeEach(() => vi.useFakeTimers({ now: new Date(2026, 4, 21, 15), toFake: ['Date'] }));
  afterEach(() => vi.useRealTimers());
  const at = (...when: [number, number, number, number, number]) => new Date(...when).getTime();
  it('are near ones by their day', () => {
    expect(formatDate(at(2026, 4, 21, 9, 5))).toMatch(/^Today, .*9/);
    expect(formatDate(at(2026, 4, 20, 23, 59))).toMatch(/^Yesterday, .*59/);
    expect(formatDate(at(2026, 4, 19, 9, 5))).not.toMatch(/day,/);
    expect(formatDate(at(2026, 4, 22, 9, 5))).not.toMatch(/day,/);
  });
  it('are written in the way that was chosen', () => {
    expect(formatDate(at(2026, 0, 2, 3, 4), 'iso')).toBe('2026-01-02 03:04');
    expect(formatDate(at(2026, 4, 21, 9, 5), 'short')).toMatch(/26/);
    expect(formatDate(at(2026, 4, 21, 9, 5), 'long')).toMatch(/2026/);
  });
  it('are empty when they are not known', () => expect([0, NaN, 1e300].map((time) => formatDate(time))).toEqual(['', '', '']));
});
