import { nameOf } from '../around/places';
import { formatLeft, formatMs, formatSize, formatSpeed, plural } from '../state/formats';
import type { Ask, Known, NearbyState, Other, Transfer } from './api';

export const isGoing = ({ state }: Transfer): boolean => state === 'waiting' || state === 'confirming' || state === 'running' || state === 'broken';

/** `123456` is easier to compare as `123 456`. */
export const spacedCode = (code: string): string => code.replace(/^(\d{3})(\d{3})$/, '$1 $2');

/** What is about to be sent: `Send “a.stp” to…`, `Send 3 files to…` */
export const headingOf = (paths: readonly string[]): string => (paths.length === 0 ? 'Nearby' : `Send ${paths.length === 1 ? `“${nameOf(paths[0])}”` : plural(paths.length, 'file')} to…`);

export function titleOf(transfer: Transfer): string {
  const { name, isSending, state, allFiles, files } = transfer;
  const all = allFiles > 0 ? plural(allFiles, 'file') : 'files';
  const way = isSending ? `to ${name}` : `from ${name}`;
  switch (state) {
    case 'waiting':
      return transfer.code ? `Waiting for ${name}` : `Calling ${name}`;
    case 'confirming':
      return `Is it really ${name}?`;
    case 'running':
    case 'broken':
      return `${isSending ? 'Sending' : 'Receiving'} ${all} ${way}`;
    case 'done':
      return `${isSending ? 'Sent' : 'Received'} ${plural(files, 'file')} ${way} in ${formatMs(transfer.ms)}`;
    case 'failed':
      return `${isSending ? 'Sending' : 'Receiving'} ${way} did not work`;
    case 'cancelled':
      return `${isSending ? 'Sending' : 'Receiving'} ${way} was cancelled`;
    case 'refused':
      return `${name} did not accept it`;
  }
}

/** From 0 to 1. Empty files have no bytes, and are counted. */
export function shareOf({ bytes, allBytes, files, allFiles }: Transfer): number {
  const share = allBytes > 0 ? bytes / allBytes : allFiles > 0 ? files / allFiles : 0;
  return Math.min(Math.max(share, 0), 1);
}

/** `3.2 GB of 8.0 GB · 110 MB/s · 44 s left` */
export function progressOf({ bytes, allBytes, speed }: Transfer): string {
  const left = speed > 0 ? formatLeft(((allBytes - bytes) / speed) * 1000) : '';
  return [`${formatSize(bytes)} of ${formatSize(allBytes)}`, speed > 0 && formatSpeed(speed), left && bytes < allBytes && `${left} left`].filter(Boolean).join(' · ');
}

/** `12 of 40 files are here already`, for something that came in part before. Empty when nothing did. */
export const hereOf = ({ here, files }: Pick<Ask, 'here' | 'files'>, isSending = false): string => (here > 0 ? `${here} of ${plural(files, 'file')} ${files === 1 ? 'is' : 'are'} ${isSending ? 'there' : 'here'} already` : '');

/** `3 files, 1.2 GB` */
export const amountOf = ({ files, bytes }: Ask): string => (files > 0 ? `${plural(files, 'file')}, ${formatSize(bytes)}` : 'only empty folders');

/** Names are free to choose. Where one is there twice, or is that of a computer known by another key, only the code tells them apart. */
export function isNameUnsure(other: Other, { others, trusted, known }: Pick<NearbyState, 'others' | 'trusted' | 'known'>): boolean {
  const same = (name: string) => name.trim().toLowerCase() === other.name.trim().toLowerCase();
  if (other.isTrusted || other.isKnown) return false;
  return others.some(({ id, name }) => id !== other.id && same(name)) || [...trusted, ...known].some(({ name }) => same(name));
}

/** All computers that were confirmed in one way or the other, each once. */
export function confirmedOf({ trusted, known }: Pick<NearbyState, 'trusted' | 'known'>): (Known & { isTrusted: boolean })[] {
  const keys = new Set(trusted.map(({ key }) => key));
  return [...trusted.map((one) => ({ ...one, isTrusted: true })), ...known.filter(({ key }) => !keys.has(key)).map((one) => ({ ...one, isTrusted: false }))];
}

/** How much of all that is going on is done, or `null` when nothing is. */
export function shareOfAll(transfers: readonly Transfer[]): number | null {
  const going = transfers.filter(isGoing);
  return going.length ? going.reduce((sum, transfer) => sum + shareOf(transfer), 0) / going.length : null;
}
