import { useEffect, useRef, useState } from 'react';
import { CheckIcon, CloseIcon } from '../icons';
import type { JobsPanelProps } from '../props';
import { formatDate, formatMs, formatSize, plural } from '../state/formats';
import type { Job, JobQuestion } from '../types';
import { DownIcon, PauseIcon, ResumeIcon, UnfoldIcon, WarningIcon } from './icons';
import { compareFiles, isOver, progressOf, shareOf, spokenOf, titleOf } from './jobWords';
import { nameOf } from './places';
import './around.css';

/** More of them say nothing new, and make the page slow. */
const MOST_PROBLEMS = 200;
const IS_MAC = /Mac/.test(navigator.userAgent);

function Bar({ job }: { job: Job }) {
  const share = shareOf(job);
  const percent = share === null ? undefined : Math.round(share * 100);
  return (
    <div className="jobs-bar" role="progressbar" aria-label="Progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} data-unknown={share === null || undefined} data-paused={job.state === 'paused' || job.state === 'asking' || undefined}>
      <span style={{ width: `${(share ?? 0) * 100}%` }} />
    </div>
  );
}

function Question({ question, onAnswer }: { question: JobQuestion; onAnswer: (choice: 'replace' | 'skip' | 'both' | 'cancel', isForAll: boolean) => void }) {
  const [isForAll, setIsForAll] = useState(false);
  /** A second click must not answer the next question, which nobody has read yet. */
  const [isAnswered, setIsAnswered] = useState(false);
  const answer = (choice: 'replace' | 'skip' | 'both' | 'cancel') => {
    setIsAnswered(true);
    onAnswer(choice, isForAll);
  };
  const { newer, larger } = compareFiles(question);
  const sides = [
    ['from', 'The one you bring'],
    ['to', 'The one that is there'],
  ] as const;
  return (
    <div className="jobs-question" role="group" aria-label="Two files of the same name">
      <p>
        There is already a file <strong>“{nameOf(question.to.path)}”</strong>.
      </p>
      <div className="jobs-sides">
        {sides.map(([side, label]) => {
          const { path, size, modified } = question[side];
          return (
            <div key={side} className="jobs-side" title={path}>
              <strong>{label}</strong>
              <span>
                {formatSize(size)}
                {larger === side && <em>larger</em>}
              </span>
              <span>
                {formatDate(modified)}
                {newer === side && <em>newer</em>}
              </span>
            </div>
          );
        })}
      </div>
      {!newer && !larger && <p className="jobs-same">Both have the same size and date.</p>}
      <label className="jobs-all">
        <input type="checkbox" checked={isForAll} onChange={(event) => setIsForAll(event.target.checked)} /> Do this for all
      </label>
      <div className="jobs-answers">
        <button type="button" className="button button-main" disabled={isAnswered} onClick={() => answer('replace')}>
          Replace
        </button>
        <button type="button" className="button" disabled={isAnswered} onClick={() => answer('skip')}>
          Skip
        </button>
        <button type="button" className="button" title="The new one gets a number behind its name" disabled={isAnswered} onClick={() => answer('both')}>
          Keep both
        </button>
        <button type="button" className="button" disabled={isAnswered} onClick={() => answer('cancel')}>
          Cancel
        </button>
      </div>
    </div>
  );
}

function Card({ job, onControl, onAnswer, onForget, onShow }: { job: Job } & Omit<JobsPanelProps, 'jobs'>) {
  const isEnded = isOver(job);
  const progress = progressOf(job);
  return (
    <li className="jobs-card" data-state={job.state}>
      <div className="jobs-title">
        {job.state === 'done' && !job.problems.length && (
          <span className="jobs-good">
            <CheckIcon size={16} />
          </span>
        )}
        {(job.state === 'failed' || job.problems.length > 0) && (
          <span className="jobs-bad">
            <WarningIcon size={16} />
          </span>
        )}
        <strong title={job.place}>{titleOf(job, IS_MAC)}</strong>
        {job.state === 'done' && job.made.length > 0 && (
          <button type="button" className="link" onClick={() => onShow(job)}>
            Show
          </button>
        )}
        {(job.state === 'running' || job.state === 'counting') && (
          <button type="button" className="tool jobs-tool" title="Pause" aria-label="Pause" onClick={() => onControl(job.id, 'pause')}>
            <PauseIcon size={16} />
          </button>
        )}
        {job.state === 'paused' && (
          <button type="button" className="tool jobs-tool" title="Go on" aria-label="Go on" onClick={() => onControl(job.id, 'resume')}>
            <ResumeIcon size={16} />
          </button>
        )}
        {isEnded ? (
          <button type="button" className="tool jobs-tool" title="Close" aria-label="Close" onClick={() => onForget(job.id)}>
            <CloseIcon size={15} />
          </button>
        ) : (
          <button type="button" className="tool jobs-tool" title="Cancel" aria-label="Cancel" onClick={() => onControl(job.id, 'cancel')}>
            <CloseIcon size={15} />
          </button>
        )}
      </div>
      {!isEnded && (
        <>
          <Bar job={job} />
          <div className="jobs-numbers">
            <span>{progress}</span>
            <span>{formatMs(job.ms)}</span>
          </div>
          {job.state !== 'asking' && (
            <div className="jobs-current" title={job.current}>
              {nameOf(job.current)}
            </div>
          )}
        </>
      )}
      {job.state === 'asking' && job.question && <Question key={job.question.to.path} question={job.question} onAnswer={(choice, isForAll) => onAnswer(job.id, choice, isForAll)} />}
      {isEnded && job.files > 0 && job.skipped > 0 && <div className="jobs-numbers">{plural(job.skipped, 'file')} skipped</div>}
      {job.problems.length > 0 && (
        <details className="jobs-problems" open={job.state === 'failed' || undefined}>
          <summary>{job.problems.length === 1 ? 'One could not be done' : `${job.problems.length.toLocaleString()} could not be done`}</summary>
          <ul>
            {job.problems.slice(0, MOST_PROBLEMS).map(({ path, reason }, at) => (
              <li key={`${at} ${path}`} title={path}>
                <strong>{nameOf(path)}</strong>
                <span>{reason}</span>
              </li>
            ))}
            {job.problems.length > MOST_PROBLEMS && <li>and {(job.problems.length - MOST_PROBLEMS).toLocaleString()} more</li>}
          </ul>
        </details>
      )}
    </li>
  );
}

/** Says what begins, ends or asks. What goes on between is only shown. */
function useSpoken(jobs: readonly Job[]): string {
  const [spoken, setSpoken] = useState('');
  const known = useRef(new Map<number, Job['state']>());
  useEffect(() => {
    const before = known.current;
    known.current = new Map(jobs.map(({ id, state }) => [id, state]));
    const changed = jobs.filter(({ id, state }) => state !== 'counting' && before.get(id) !== state);
    if (changed.length) setSpoken(changed.map((job) => spokenOf(job, IS_MAC)).join('. '));
  }, [jobs]);
  return spoken;
}

export function JobsPanel({ jobs, ...does }: JobsPanelProps) {
  const [isFolded, setIsFolded] = useState(false);
  const spoken = useSpoken(jobs);
  const going = jobs.filter((job) => !isOver(job));
  const ended = jobs.filter(isOver);
  // A question is not overlooked.
  const isShort = isFolded && !jobs.some(({ state }) => state === 'asking');
  const shares = going.map(shareOf).filter((share) => share !== null);
  const share = shares.length ? shares.reduce((sum, one) => sum + one, 0) / going.length : null;
  const title = going.length === 1 ? titleOf(going[0], IS_MAC) : going.length ? plural(going.length, 'task') : ended.length === 1 ? titleOf(ended[0], IS_MAC) : `${plural(ended.length, 'task')} finished`;
  return (
    <>
      <div className="jobs-spoken" role="status" aria-live="polite">
        {spoken}
      </div>
      {jobs.length > 0 && (
        <section className="jobs" aria-label="Work on files" data-folded={isShort || undefined}>
          <header className="jobs-head">
            <strong>{isShort ? title : going.length ? 'Working' : 'Finished'}</strong>
            {isShort && share !== null && <span className="jobs-percent">{Math.round(share * 100)} %</span>}
            {!isShort && ended.length > 1 && (
              <button type="button" className="link" onClick={() => ended.forEach(({ id }) => does.onForget(id))}>
                Clear
              </button>
            )}
            <button type="button" className="tool jobs-tool" aria-expanded={!isShort} title={isShort ? 'Show all' : 'Show one line'} aria-label={isShort ? 'Show all' : 'Show one line'} onClick={() => setIsFolded(!isShort)}>
              {isShort ? <UnfoldIcon size={15} /> : <DownIcon size={15} />}
            </button>
            {isShort && share !== null && <span className="jobs-line" style={{ width: `${share * 100}%` }} />}
          </header>
          {!isShort && (
            <ul className="jobs-list">
              {jobs.map((job) => (
                <Card key={job.id} job={job} {...does} />
              ))}
            </ul>
          )}
        </section>
      )}
    </>
  );
}
