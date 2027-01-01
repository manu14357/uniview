import { daysAround, isoDay, isoTime } from './days';
import type { Settings } from './settings';

const whole = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });
const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

export function formatSize(bytes: number, how: Settings['sizes'] = 'auto'): string {
  if (how === 'bytes') return `${whole.format(bytes)} B`;
  // No file that has something in it looks empty.
  if (how === 'kb') return `${whole.format(Math.ceil(bytes / 1000))} KB`;
  let value = bytes;
  let power = 0;
  // From 999.5 on it would be rounded to 1000.
  while (value >= (power ? 999.5 : 1000) && power < UNITS.length - 1) {
    value /= 1000;
    power++;
  }
  return `${power && value < 9.95 ? value.toFixed(1) : whole.format(value)} ${UNITS[power]}`;
}

const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' });
const day = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
const short = new Intl.DateTimeFormat(undefined, { dateStyle: 'short', timeStyle: 'short' });
const long = new Intl.DateTimeFormat(undefined, { dateStyle: 'long', timeStyle: 'short' });

/** Empty when the time is not known. */
export function formatDate(time: number, how: Settings['dates'] = 'relative'): string {
  // Further away is no date, and `Intl` would throw.
  if (!time || !(Math.abs(time) <= 8.64e15)) return '';
  if (how === 'iso') return `${isoDay(time)} ${isoTime(time)}`;
  if (how === 'short') return short.format(time);
  if (how === 'long') return long.format(time);
  const { today, yesterday } = daysAround(Date.now());
  if (isoDay(time) === isoDay(today)) return `Today, ${clock.format(time)}`;
  return time >= yesterday && time < today ? `Yesterday, ${clock.format(time)}` : day.format(time);
}

/** `0.8 ms`, `12 ms`, `1,240 ms`, and from ten seconds on `12.4 s`. */
export function formatMs(ms: number): string {
  if (Math.round(ms) >= 10_000) return `${(ms / 1000).toFixed(1)} s`;
  return `${ms > 0 && ms < 9.95 ? ms.toFixed(1) : whole.format(ms)} ms`;
}

export const formatSpeed = (bytesPerSecond: number) => `${formatSize(Math.round(Math.max(bytesPerSecond, 0)))}/s`;

/** How long something will still take, roughly: `12 s`, `3 min`, `1 h 20 min`. Empty when nobody knows. */
export function formatLeft(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return '';
  const seconds = Math.max(Math.ceil(ms / 1000), 1);
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return minutes % 60 ? `${whole.format(hours)} h ${minutes % 60} min` : `${whole.format(hours)} h`;
}

/** `1 file`, `1,240 files` */
export const plural = (count: number, one: string, many = `${one}s`) => `${whole.format(count)} ${count === 1 ? one : many}`;
