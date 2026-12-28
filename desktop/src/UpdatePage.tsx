import { useEffect, useRef, useState } from 'react';
import { LogoIcon } from './icons';
import { installUpdate } from './useUpdate';

const RELEASES = 'https://github.com/manu14357/uniview/releases/latest';

interface UpdatePageProps {
  /** The version that runs, and the new one. */
  version: string;
  newer: string;
  /** The app is not used before the new version is there. */
  isNeeded: boolean;
  /** The files to open again after it. */
  open: string[];
  onLater: () => void;
}

/** Asks to install a newer version. Nobody is shut out by a download that fails: then the app goes on as it is. */
export function UpdatePage({ version, newer, isNeeded, open, onLater }: UpdatePageProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [state, setState] = useState<'ask' | 'busy' | 'failed'>('ask');
  const [part, setPart] = useState<number | null>(null);
  const canLeave = state === 'failed' || (state === 'ask' && !isNeeded);
  useEffect(() => dialog.current?.showModal(), []);
  const install = () => {
    setState('busy');
    setPart(null);
    installUpdate(open, setPart).catch(() => setState('failed'));
  };
  const percent = part === null ? null : Math.round(part * 100);
  return (
    <dialog
      ref={dialog}
      className="update"
      aria-label="New version"
      onCancel={(event) => {
        event.preventDefault();
        if (canLeave) onLater();
      }}
      onKeyDown={(event) => event.key === 'Escape' && !canLeave && event.preventDefault()}
    >
      <span className="update-mark">
        <LogoIcon size={30} />
      </span>
      <h1>{state === 'failed' ? 'The update did not work' : state === 'busy' ? `Installing UniView ${newer}` : `UniView ${newer} is here`}</h1>
      <p>
        {state === 'failed'
          ? 'The new version could not be downloaded or installed. Check your connection and try again.'
          : state === 'busy'
            ? 'UniView starts again by itself when it is done.'
            : `You have version ${version}. ${isNeeded ? 'Install the new version to go on.' : 'The new version takes a moment to install.'}${open.length ? ' Your open files come back after it.' : ''}`}
      </p>
      {state === 'busy' ? (
        <div className="update-progress">
          <div role="progressbar" aria-label="Download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent ?? undefined} data-unknown={part === null || undefined}>
            <span style={{ width: `${percent ?? 0}%` }} />
          </div>
          <span>{percent === null ? 'Connecting…' : percent < 100 ? `${percent}%` : 'Installing…'}</span>
        </div>
      ) : (
        <div className="update-buttons">
          <button type="button" className="button button-main button-large" autoFocus onClick={install}>
            {state === 'failed' ? 'Try again' : 'Update now'}
          </button>
          {canLeave && (
            <button type="button" className="button button-large" onClick={onLater}>
              {state === 'failed' ? `Go on with ${version}` : 'Later'}
            </button>
          )}
        </div>
      )}
      {state === 'failed' && (
        <a className="link" href={RELEASES} target="_blank" rel="noreferrer">
          Download it from the web page
        </a>
      )}
    </dialog>
  );
}
