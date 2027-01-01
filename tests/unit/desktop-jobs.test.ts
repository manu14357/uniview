import { describe, expect, it } from 'vitest';
import { isEnded, isForgotten, withJob } from '../../desktop/src/state/jobs';
import type { Job } from '../../desktop/src/types';

const job = (id: number, state: Job['state'] = 'running', problems: Job['problems'] = []): Job => ({ id, kind: 'move', state, place: '/work', current: '', files: 0, allFiles: 0, bytes: 0, allBytes: 0, speed: 0, ms: 0, question: null, problems, made: [], skipped: 0 });

describe('the list of jobs', () => {
  it('is in the order they were started', () => {
    const jobs = [3, 1, 2].reduce((all, id) => withJob(all, job(id)), [] as Job[]);
    expect(jobs.map(({ id }) => id)).toEqual([1, 2, 3]);
    expect(withJob(jobs, job(2, 'paused')).map(({ state }) => state)).toEqual(['running', 'paused', 'running']);
  });
  it('keeps those that have something to say', () => {
    const states: Job['state'][] = ['counting', 'running', 'paused', 'asking', 'done', 'failed', 'cancelled'];
    expect(states.filter((state) => isEnded(job(1, state)))).toEqual(['done', 'failed', 'cancelled']);
    expect(states.filter((state) => isForgotten(job(1, state)))).toEqual(['done', 'cancelled']);
    expect(isForgotten(job(1, 'done', [{ path: '/a', reason: 'It is open.' }]))).toBe(false);
  });
});
