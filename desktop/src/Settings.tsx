import { useEffect, useRef, useState, type ReactNode } from 'react';
import { clearModelCache } from '../../src';
import { api, type Association, type KnownParts } from './api';
import { CheckIcon, CloseIcon } from './icons';

declare const __UNIVIEW_VERSION__: string;

export type Theme = 'light' | 'auto' | 'dark';

const SHORTCUTS: [string, string][] = [
  ['Ctrl+O', 'Open files'],
  ['Ctrl+W', 'Close the tab'],
  ['Ctrl+Tab', 'Next tab'],
  ['Ctrl+PageUp / PageDown', 'File before / next file'],
  ['Alt+← / →', 'Back / forward'],
  ['Alt+↑', 'Folder above'],
  ['Ctrl+F', 'Search'],
  ['Space', 'Preview the selected file'],
  ['Enter', 'Open the selected file'],
  ['Ctrl+I', 'Properties of the open file'],
  ['Ctrl+B', 'Show or hide the sidebar'],
  ['F5', 'Look again for files'],
  ['F11', 'Full screen'],
];

function Line({ title, about, children }: { title: string; about?: ReactNode; children?: ReactNode }) {
  return (
    <div className="line">
      <div>
        <strong>{title}</strong>
        {about && <p>{about}</p>}
      </div>
      <div className="line-control">{children}</div>
    </div>
  );
}

interface SettingsProps {
  theme: Theme;
  onTheme: (theme: Theme) => void;
  isMac: boolean;
  version: string;
  hasRecent: boolean;
  onForgetRecent: () => void;
  /** Looks for a newer version, and tells whether there is one. */
  onCheck: () => Promise<boolean>;
  onProblem: (text: string) => void;
  onClose: () => void;
}

export function Settings({ theme, onTheme, isMac, version, hasRecent, onForgetRecent, onCheck, onProblem, onClose }: SettingsProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [association, setAssociation] = useState<Association | null>(null);
  const [isCleared, setIsCleared] = useState(false);
  const [checked, setChecked] = useState('');
  const [known, setKnown] = useState<KnownParts | null>(null);
  useEffect(() => {
    dialog.current?.showModal();
    api.association().then(setAssociation, () => undefined);
    api.knownParts().then(setKnown, () => undefined);
  }, []);
  const associate = (isOn: boolean) => api.setAssociation(isOn).then(setAssociation, (cause) => onProblem(String(cause)));
  const lookForUpdate = () => {
    setChecked('Looking…');
    onCheck().then(
      (isNewer) => (isNewer ? dialog.current?.close() : setChecked('This is the newest version.')),
      () => setChecked('The newest version could not be looked up. Check your connection.'),
    );
  };
  return (
    <dialog ref={dialog} className="settings" aria-label="Settings" onClose={onClose} onClick={(event) => event.target === dialog.current && dialog.current?.close()}>
      <div className="settings-inner">
        <header>
          <h1>Settings</h1>
          <button type="button" className="tool" aria-label="Close" onClick={() => dialog.current?.close()}>
            <CloseIcon />
          </button>
        </header>
        <Line title="Look">
          <div className="segments" role="radiogroup" aria-label="Look">
            {(['light', 'auto', 'dark'] as const).map((mode) => (
              <button key={mode} type="button" role="radio" aria-checked={theme === mode} onClick={() => onTheme(mode)}>
                {{ light: 'Light', auto: 'System', dark: 'Dark' }[mode]}
              </button>
            ))}
          </div>
        </Line>
        {association === 'bySystem' ? (
          <Line title="Open with UniView" about="Right-click a file in the Finder and choose Open With. “Get Info” there also makes UniView the usual app for a kind of file." />
        ) : (
          <>
            <Line title="Open with UniView" about="Offer UniView when you right-click a file in the Explorer. Your usual programs stay as they are.">
              <button type="button" className="switch" role="switch" aria-checked={association === 'on'} aria-label="Open with UniView" disabled={!association} onClick={() => associate(association !== 'on')} />
            </Line>
            {association === 'on' && (
              <Line title="Usual program" about="Choose in the settings of Windows which kinds of files a double-click opens with UniView.">
                <button type="button" className="button" onClick={() => api.defaultApps().catch((cause) => onProblem(String(cause)))}>
                  Choose…
                </button>
              </Line>
            )}
          </>
        )}
        <Line
          title="Parts of assemblies"
          about={
            <>
              Parts are taken from the paths in the assembly. When you search your drives for missing ones, only the names and places of CAD files are kept
              {known?.files ? `: ${known.files.toLocaleString()} on ${known.drives.join(', ')}.` : ', on this computer.'}
            </>
          }
        >
          <button type="button" className="button" disabled={!known?.files} onClick={() => api.forgetParts().then(() => setKnown(null), (cause) => onProblem(String(cause)))}>
            Forget
          </button>
        </Line>
        <Line title="Kept models" about="Large 3D models are kept on this computer, so that they open faster the next time.">
          <button
            type="button"
            className="button"
            disabled={isCleared}
            onClick={() =>
              clearModelCache().then(
                () => setIsCleared(true),
                (cause) => onProblem(String(cause)),
              )
            }
          >
            {isCleared ? (
              <>
                <CheckIcon size={16} /> Cleared
              </>
            ) : (
              'Clear'
            )}
          </button>
        </Line>
        <Line title="Recent files" about="Only the names and places of the files are kept, not the files.">
          <button type="button" className="button" disabled={!hasRecent} onClick={onForgetRecent}>
            Forget
          </button>
        </Line>
        <Line title={`Version ${version}`} about={checked || 'UniView asks GitHub for a newer version when it starts. It sends nothing about you or your files.'}>
          <button type="button" className="button" disabled={checked === 'Looking…'} onClick={lookForUpdate}>
            Look for updates
          </button>
        </Line>
        <h2>Shortcuts</h2>
        <dl className="shortcuts">
          {SHORTCUTS.map(([keys, does]) => (
            <div key={keys}>
              <dt>{isMac ? keys.replace(/Ctrl\+(?!Tab)/g, '⌘').replace(/Alt\+/g, '⌥') : keys}</dt>
              <dd>{does}</dd>
            </div>
          ))}
        </dl>
        <footer>
          UniView {version} · viewer {__UNIVIEW_VERSION__} · MIT licence. UniView only looks at your files. It never changes, moves or deletes them.
        </footer>
      </div>
    </dialog>
  );
}
