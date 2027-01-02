import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { answerTo } from '../settings/commandKeys';
import { Switch } from '../settings/fields';
import { keysOf, shownKeys } from '../state/keys';
import { useHeard } from '../state/useHeard';
import { systemApi, type SystemState } from './api';
import './everywhere.css';

export type SystemLine = 'keeps-running' | 'starts-with-system' | 'win-e' | 'finder';

interface Shown {
  text?: ReactNode;
  control?: ReactNode;
  below?: ReactNode;
}

interface FinderKeysProps {
  keys: string;
  isMac: boolean;
  onKeys: (keys: string) => void;
}

/** The keys for the whole system, changed by pressing others. */
function FinderKeys({ keys, isMac, onKeys }: FinderKeysProps) {
  const [isWaiting, setIsWaiting] = useState(false);
  const [problem, setProblem] = useState('');
  useEffect(() => {
    if (!isWaiting) return;
    void systemApi.holdFinder(true).catch(() => undefined);
    const stop = () => setIsWaiting(false);
    const onKey = (event: KeyboardEvent) => {
      const answer = answerTo(event);
      if (answer === 'stop') {
        // Escape must not close the page.
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopImmediatePropagation();
        }
        return stop();
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.repeat || answer === 'wait') return;
      const pressed = answer === 'take' ? keysOf(event, isMac) : '';
      if (answer !== 'take') setProblem('A letter alone is needed for typing. Hold other keys with it.');
      if (!pressed) return;
      stop();
      onKeys(pressed);
    };
    const onElsewhere = (event: Event) => {
      if (!(event.target instanceof Element && event.target.closest('[data-waiting]'))) stop();
    };
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('pointerdown', onElsewhere, true);
    window.addEventListener('blur', onElsewhere);
    return () => {
      void systemApi.holdFinder(false).catch(() => undefined);
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('pointerdown', onElsewhere, true);
      window.removeEventListener('blur', onElsewhere);
    };
  }, [isWaiting, isMac, onKeys]);
  // The system takes the keys that are in use before this page hears them.
  useHeard('finder-keys', () => setIsWaiting(false));

  const shown = shownKeys(keys, isMac);
  return (
    <>
      <div className="everywhere-keys">
        <span>Keys</span>
        <button
          type="button"
          className="settings-page-keys"
          data-waiting={isWaiting || undefined}
          aria-label={isWaiting ? 'Press the new keys for the search from everywhere' : `Keys of the search from everywhere: ${shown}. Change`}
          title={isWaiting ? undefined : 'Click, then press the new keys'}
          onClick={() => {
            setProblem('');
            setIsWaiting(!isWaiting);
          }}
        >
          {isWaiting ? 'Press the new keys…' : <kbd>{shown}</kbd>}
        </button>
      </div>
      {isWaiting && problem && (
        <p className="settings-page-clash" role="alert">
          {problem}
        </p>
      )}
    </>
  );
}

/** The lines of the settings about UniView within the system. They show what the system really does. */
export function useSystemLines(isMac: boolean, onProblem: (cause: unknown) => void): Record<SystemLine, Shown> {
  const [state, setState] = useState<SystemState | null>(null);
  const [problem, setProblem] = useState('');
  useEffect(() => {
    const look = () => void systemApi.state().then(setState, () => undefined);
    look();
    // It can also be changed in the settings of the system, and by other programs.
    window.addEventListener('focus', look);
    return () => window.removeEventListener('focus', look);
  }, []);
  const change = (next: Promise<SystemState>) => void next.then(setState, onProblem);
  const setFinder = useCallback((isOn: boolean, keys: string) => {
    setProblem('');
    systemApi.setFinder(isOn, keys).then(setState, (cause) => setProblem(String(cause)));
  }, []);
  const onKeys = useCallback((keys: string) => setFinder(true, keys), [setFinder]);

  const place = isMac ? 'menu bar' : 'notification area beside the clock';
  const keepsRunning = state?.keepsRunning ?? false;
  const keepButton = (
    <button type="button" className="link" onClick={() => change(systemApi.keepRunning(true))}>
      Keep UniView running
    </button>
  );
  const clash = problem || state?.finderProblem;
  return {
    'keeps-running': {
      text: `After you close the last window, UniView waits in the ${place}, and the next window is there at once. It keeps some memory for that. To end it, choose Quit in the menu of its icon.`,
      control: <Switch label="Keep running in the background" value={keepsRunning} isOff={!state} onChange={(isOn) => change(systemApi.keepRunning(isOn))} />,
    },
    'starts-with-system': {
      text: keepsRunning ? `UniView starts without a window when you log in, and waits in the ${place}.` : 'UniView starts without a window when you log in. Turn on “Keep running in the background” for this.',
      control: <Switch label="Start with the computer" value={state?.startsWithSystem ?? false} isOff={!keepsRunning} onChange={(isOn) => change(systemApi.startWithSystem(isOn))} />,
    },
    'win-e': {
      control: <Switch label="Win+E opens UniView" value={state?.opensByKeys ?? false} isOff={!state || state.opensByKeys === null} onChange={(isOn) => change(systemApi.openByKeys(isOn))} />,
    },
    finder: {
      control: <Switch label="Search from everywhere" value={state?.finds ?? false} isOff={!state} onChange={(isOn) => state && setFinder(isOn, state.finderKeys)} />,
      below: state && (state.finds || clash) && (
        <>
          <FinderKeys keys={state.finderKeys} isMac={isMac} onKeys={onKeys} />
          {clash && (
            <p className="settings-page-clash" role="alert">
              {clash}
            </p>
          )}
          {state.finds && !keepsRunning && <p className="everywhere-hint">It works only while UniView is running. {keepButton}</p>}
        </>
      ),
    },
  };
}
