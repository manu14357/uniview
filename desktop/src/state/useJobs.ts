import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api';
import type { Job, JobRequest } from '../types';
import { isEnded, isForgotten, withJob } from './jobs';
import { useHeard } from './useHeard';

/** So long a job that went well is still shown. */
const SHOWN_MS = 4000;

/** What is copied, moved, deleted and packed. `onDone` is called once for each job, however it ended. */
export function useJobs(onDone: (job: Job) => void) {
  const [jobs, setJobs] = useState<Job[]>([]);
  const ended = useRef(new Set<number>());
  const timers = useRef(new Map<number, ReturnType<typeof setTimeout>>());

  const forget = useCallback((id: number) => {
    clearTimeout(timers.current.get(id));
    timers.current.delete(id);
    setJobs((now) => now.filter((job) => job.id !== id));
  }, []);
  useEffect(() => {
    const waiting = timers.current;
    return () => waiting.forEach((timer) => clearTimeout(timer));
  }, []);

  useHeard<Job>('job', (job) => {
    if (ended.current.has(job.id)) return;
    setJobs((now) => withJob(now, job));
    if (!isEnded(job)) return;
    ended.current.add(job.id);
    if (isForgotten(job)) timers.current.set(job.id, setTimeout(() => forget(job.id), SHOWN_MS));
    onDone(job);
  });

  const start = useCallback((request: JobRequest) => api.startJob(request), []);
  // A job may end just before it hears of this. Then there is nothing to do any more.
  const control = useCallback((id: number, what: 'pause' | 'resume' | 'cancel') => void api.controlJob(id, what).catch(() => undefined), []);
  const answer = useCallback((id: number, choice: 'replace' | 'skip' | 'both' | 'cancel', isForAll: boolean) => void api.answerJob(id, choice, isForAll).catch(() => undefined), []);
  return { jobs, start, control, answer, forget };
}
