import type { Job } from '../types';

export const isEnded = ({ state }: Job) => state === 'done' || state === 'failed' || state === 'cancelled';

/** Goes away by itself: there is nothing that the user has to read. */
export const isForgotten = (job: Job) => isEnded(job) && job.state !== 'failed' && !job.problems.length;

/** The jobs in the order they were started, with what is new of one of them. */
export function withJob(jobs: Job[], job: Job): Job[] {
  if (jobs.some(({ id }) => id === job.id)) return jobs.map((one) => (one.id === job.id ? job : one));
  return [...jobs, job].sort((a, b) => a.id - b.id);
}
