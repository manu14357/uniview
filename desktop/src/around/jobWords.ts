import { formatLeft, formatMs, formatSize, formatSpeed, plural } from '../state/formats';
import type { Job, JobQuestion } from '../types';
import { nameOf } from './places';

export const isOver = ({ state }: Job): boolean => state === 'done' || state === 'failed' || state === 'cancelled';

const binOf = (isMac: boolean) => (isMac ? 'the Trash' : 'the Recycle Bin');

/** From what, and to where: `1,204 files to Parts`. */
function aboutOf(job: Job, count: number, isMac: boolean): string {
  const files = count > 0 ? plural(count, 'file') : 'files';
  const place = nameOf(job.place);
  switch (job.kind) {
    case 'copy':
    case 'move':
    case 'extract':
      return place ? `${files} to ${place}` : files;
    case 'pack':
      return place ? `${files} into ${place}` : files;
    case 'trash':
      return `${files} to ${binOf(isMac)}`;
    case 'delete':
      return place ? `${files} from ${place}` : files;
    case 'tidy':
      return place ? `${files} in ${place}` : files;
  }
}

const DOING: Record<Job['kind'], string> = { copy: 'Copying', move: 'Moving', trash: 'Moving', delete: 'Deleting', extract: 'Extracting', pack: 'Packing', tidy: 'Tidying up' };
const DONE: Record<Job['kind'], string> = { copy: 'Copied', move: 'Moved', trash: 'Moved', delete: 'Deleted', extract: 'Extracted', pack: 'Packed', tidy: 'Tidied up' };

/** What a job does, or did: `Copying 1,204 files to Parts`, `Copied 1,204 files in 842 ms`. */
export function titleOf(job: Job, isMac: boolean): string {
  switch (job.state) {
    case 'counting':
      return job.allFiles > 0 ? `Counting: ${plural(job.allFiles, 'file')} so far` : 'Counting the files';
    case 'running':
    case 'paused':
    case 'asking':
      return `${DOING[job.kind]} ${aboutOf(job, job.allFiles, isMac)}`;
    case 'done':
      if (job.files === 0 && job.skipped > 0) return `${plural(job.skipped, 'file')} skipped, nothing was changed`;
      if (job.files === 0) return `Done in ${formatMs(job.ms)}`;
      return `${DONE[job.kind]} ${job.kind === 'trash' ? aboutOf(job, job.files, isMac) : plural(job.files, 'file')} in ${formatMs(job.ms)}`;
    case 'failed':
      return `${DOING[job.kind]} did not work`;
    case 'cancelled':
      if (job.files === 0) return 'Cancelled, nothing was changed';
      return job.allFiles > 0 ? `Cancelled after ${job.files.toLocaleString()} of ${plural(job.allFiles, 'file')}` : `Cancelled after ${plural(job.files, 'file')}`;
  }
}

/** From 0 to 1, or `null` while it is not known. */
export function shareOf({ state, bytes, allBytes, files, allFiles }: Job): number | null {
  if (state === 'counting') return null;
  const share = allBytes > 0 ? bytes / allBytes : allFiles > 0 ? files / allFiles : null;
  return share === null ? null : Math.min(Math.max(share, 0), 1);
}

/** `3.2 GB of 8 GB · 410 MB/s · 12 s left`. Files that are only moved have no bytes to copy, and are counted. */
export function progressOf(job: Job): string {
  if (job.state === 'counting') return job.allBytes > 0 ? formatSize(job.allBytes) : '';
  if (job.allBytes <= 0) return job.allFiles > 0 ? `${job.files.toLocaleString()} of ${plural(job.allFiles, 'file')}` : '';
  const parts = [`${formatSize(job.bytes)} of ${formatSize(job.allBytes)}`];
  if (job.state === 'paused') parts.push('paused');
  else if (job.state === 'running' && job.speed > 0) {
    const left = formatLeft(((job.allBytes - job.bytes) / job.speed) * 1000);
    parts.push(formatSpeed(job.speed), left && `${left} left`);
  }
  return parts.filter(Boolean).join(' · ');
}

/** What is said aloud: only when something begins, ends or asks, not for every step. */
export function spokenOf(job: Job, isMac: boolean): string {
  if (job.state === 'asking') return job.question ? `There is already a file “${nameOf(job.question.to.path)}”. What should happen with it?` : '';
  if (job.state === 'paused') return 'Paused';
  const problems = isOver(job) && job.problems.length ? `. ${plural(job.problems.length, 'problem')}` : '';
  return titleOf(job, isMac) + problems;
}

export interface Comparison {
  newer: 'from' | 'to' | null;
  larger: 'from' | 'to' | null;
}

/** Which of two files of the same name is newer, and which is larger. Some drives only keep every second second. */
export function compareFiles({ from, to }: JobQuestion): Comparison {
  const later = from.modified - to.modified;
  return {
    newer: Math.abs(later) <= 2000 || !from.modified || !to.modified ? null : later > 0 ? 'from' : 'to',
    larger: from.size === to.size ? null : from.size > to.size ? 'from' : 'to',
  };
}
