import { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { api } from '../api';
import { CheckIcon, CopyIcon } from '../icons';
import { formatMs, plural } from '../state/formats';
import type { SpeedResult } from '../types';

interface Speed {
  results: SpeedResult[];
  isRunning: boolean;
  run: () => void;
}

/** A test goes on when the settings are closed, and is found again when they are opened. */
let running: Promise<SpeedResult[]> | null = null;

/** Kept by the page, so that the results are still there after a look at another section. */
export function useSpeed(onProblem: (cause: unknown) => void): Speed {
  const [results, setResults] = useState<SpeedResult[]>([]);
  const [isRunning, setIsRunning] = useState(running !== null);
  const follow = useCallback(
    (test: Promise<SpeedResult[]>) => {
      setIsRunning(true);
      test.then(setResults, onProblem).finally(() => setIsRunning(false));
    },
    [onProblem],
  );
  useEffect(() => {
    const heard = listen<SpeedResult>('speed', ({ payload }) => {
      // One that comes late is already among those at the end.
      if (running) setResults((now) => [...now, payload]);
    });
    return () => void heard.then((stop) => stop());
  }, []);
  useEffect(() => {
    if (running) follow(running);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const run = useCallback(() => {
    if (running) return;
    setResults([]);
    running = api.testSpeed().finally(() => {
      running = null;
    });
    follow(running);
  }, [follow]);
  return { results, isRunning, run };
}

const filesOf = ({ files }: SpeedResult) => (files > 0 ? plural(files, 'file') : '');

export function SpeedTest({ speed: { results, isRunning, run }, about, onProblem }: { speed: Speed; about: string; onProblem: (cause: unknown) => void }) {
  const [isCopied, setIsCopied] = useState(false);
  const longest = Math.max(...results.map(({ ms }) => ms), Number.MIN_VALUE);
  const copy = () => {
    const lines = results.map((result) => `${result.name}: ${[filesOf(result), formatMs(result.ms)].filter(Boolean).join(' in ')}`);
    navigator.clipboard.writeText([about, ...lines].join('\n')).then(
      () => setIsCopied(true),
      () => onProblem('The results could not be copied.'),
    );
  };
  return (
    <div className="settings-page-speed">
      <div className="settings-page-buttons">
        <button
          type="button"
          className="button button-main"
          disabled={isRunning}
          onClick={() => {
            setIsCopied(false);
            run();
          }}
        >
          {isRunning ? 'Testing…' : 'Test the speed'}
        </button>
        {results.length > 0 && !isRunning && (
          <button type="button" className="button" onClick={copy}>
            {isCopied ? <CheckIcon size={16} /> : <CopyIcon size={16} />} {isCopied ? 'Copied' : 'Copy the results'}
          </button>
        )}
      </div>
      <ol aria-live="polite" aria-busy={isRunning}>
        {results.map((result, at) => (
          <li key={at}>
            <span>
              {result.name}
              {result.files > 0 && <small>{filesOf(result)}</small>}
            </span>
            <strong>{formatMs(result.ms)}</strong>
            <i aria-hidden="true">
              <b style={{ width: `${Math.max((result.ms / longest) * 100, 1)}%` }} />
            </i>
          </li>
        ))}
      </ol>
      {results.length > 0 && <p>A shorter bar is faster. The system still has these new files in its memory: files that were not used for a while, and those on network drives, take longer.</p>}
    </div>
  );
}
