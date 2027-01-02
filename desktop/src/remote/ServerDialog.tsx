import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { WarningIcon } from '../around/icons';
import { Modal } from '../around/Modal';
import { CheckIcon } from '../icons';
import { remoteApi, type Asks, type KnownServer, type Tested } from './api';
import {
  draftOf,
  draftOfServer,
  inLines,
  problemOf,
  serverOf,
  withAddress,
  wordsOf,
  type Draft,
} from './draft';
import './remote.css';

function Fingerprint({ value }: { value: string }) {
  return (
    <code className="remote-fingerprint" aria-label="Fingerprint of the certificate">
      {inLines(value).map((line) => (
        <span key={line}>{line}</span>
      ))}
    </code>
  );
}

const Warning = ({ children }: { children: ReactNode }) => (
  <div className="remote-warning" role="alert">
    <WarningIcon size={17} />
    <div>{children}</div>
  </div>
);

interface ServerDialogProps {
  /** The one to change, or `null` for a new one. */
  server: KnownServer | null;
  /** For a new one: what was typed already. */
  typed?: string;
  isMac: boolean;
  /** `note`: it is kept, but something is not as it should be. */
  onDone: (saved: KnownServer | null, note?: string | null) => void;
}

/** A new server, or a change of one. Nothing is kept before the user says so. */
export function ServerDialog({ server, typed = '', isMac, onDone }: ServerDialogProps) {
  const [draft, setDraft] = useState<Draft>(() =>
    server ? draftOfServer(server) : draftOf(typed),
  );
  const [tested, setTested] = useState<Tested | null>(null);
  const [busy, setBusy] = useState<'test' | 'save' | null>(null);
  /** What is wrong with the fields is only told after the first try. */
  const [isTried, setIsTried] = useState(false);
  const [problem, setProblem] = useState('');
  const id = useId();
  const isOpen = useRef(true);
  useEffect(() => {
    isOpen.current = true;
    return () => {
      isOpen.current = false;
    };
  }, []);
  const wrong = problemOf(draft);
  const old = server?.address ?? null;

  const change = (next: Draft) => {
    setDraft(next);
    setTested(null);
    setProblem('');
  };
  const set = (part: Partial<Draft>) => change({ ...draft, ...part });

  const test = async (now: Draft): Promise<Tested | null> => {
    setIsTried(true);
    if (problemOf(now)) return null;
    setTested(null);
    setProblem('');
    const found = await remoteApi
      .test(serverOf(now), now.password, old)
      .catch((cause): Tested => ({ kind: 'failed', text: String(cause) }));
    if (!isOpen.current) return null;
    setTested(found);
    return found;
  };
  const save = async (now: Draft) => {
    try {
      const { server: saved, note } = await remoteApi.save(serverOf(now), now.password, old);
      onDone(saved, note);
    } catch (cause) {
      setProblem(String(cause));
    }
  };
  const run = async (what: 'test' | 'save', now = draft) => {
    if (busy) return;
    setBusy(what);
    const found = await test(now);
    if (found?.kind === 'good') {
      const whole = now.start || !found.start ? now : { ...now, start: found.start };
      setDraft(whole);
      if (what === 'save') await save(whole);
    }
    if (isOpen.current) setBusy(null);
  };
  const trust = (fingerprint: string) => {
    const next = { ...draft, fingerprint };
    setDraft(next);
    void run('test', next);
  };

  const field = (name: string, label: string, input: ReactNode, hint?: string) => (
    <div className="remote-field">
      <label htmlFor={`${id}-${name}`}>{label}</label>
      <div>
        {input}
        {hint && <small id={`${id}-${name}-hint`}>{hint}</small>}
      </div>
    </div>
  );
  const plain = { spellCheck: false, autoComplete: 'off' } as const;
  const keeper = isMac ? 'the keychain' : 'Windows';

  return (
    <Modal
      className="remote-dialog"
      label={server ? 'Change the server' : 'Add a server'}
      onCancel={() => onDone(null)}
    >
      <form
        className="modal-inner"
        aria-busy={busy !== null}
        onSubmit={(event) => {
          event.preventDefault();
          void run('save');
        }}
      >
        <h1>{server ? 'Change the server' : 'Add a server'}</h1>
        <p className="remote-about">
          UniView opens FTP servers, also with encryption. SFTP servers cannot be opened yet.
        </p>
        {field(
          'host',
          'Address',
          <input
            id={`${id}-host`}
            type="text"
            value={draft.host}
            placeholder="ftp.example.com"
            data-first
            aria-describedby={`${id}-host-hint`}
            aria-invalid={(isTried && !draft.host.trim()) || undefined}
            {...plain}
            onChange={(event) => change(withAddress(draft, event.target.value))}
          />,
          'You can also paste a whole address, such as ftp://name@server/folder.',
        )}
        {field(
          'port',
          'Port',
          <input
            id={`${id}-port`}
            className="remote-port"
            type="text"
            inputMode="numeric"
            value={draft.port}
            {...plain}
            onChange={(event) => set({ port: event.target.value, fingerprint: null })}
          />,
        )}
        {field(
          'user',
          'User name',
          <input
            id={`${id}-user`}
            type="text"
            value={draft.user}
            placeholder="Empty if everybody may come in"
            {...plain}
            onChange={(event) => set({ user: event.target.value })}
          />,
        )}
        {field(
          'password',
          'Password',
          <input
            id={`${id}-password`}
            type="password"
            value={draft.password ?? ''}
            placeholder={draft.password === null ? 'As before' : ''}
            disabled={!draft.user.trim()}
            autoComplete="new-password"
            onChange={(event) => set({ password: event.target.value })}
          />,
        )}
        <label className="remote-tick">
          <input
            type="checkbox"
            checked={draft.isKept}
            disabled={!draft.user.trim()}
            onChange={(event) => set({ isKept: event.target.checked })}
          />
          <span>
            Let {keeper} keep the password. Otherwise UniView asks for it after each start.
          </span>
        </label>
        {field(
          'encryption',
          'Encryption',
          <select
            id={`${id}-encryption`}
            value={draft.isEncrypted ? 'yes' : 'no'}
            onChange={(event) => set({ isEncrypted: event.target.value === 'yes', isAware: false })}
          >
            <option value="yes">Encrypted (recommended)</option>
            <option value="no">Not encrypted</option>
          </select>,
        )}
        {!draft.isEncrypted && (
          <Warning>
            <strong>Your password and your files can be read on their way.</strong>
            <p>
              Anybody in the same network, and everybody in between, could see and change them. Only
              do this in a network that you trust.
            </p>
            <label className="remote-tick">
              <input
                type="checkbox"
                checked={draft.isAware}
                onChange={(event) => set({ isAware: event.target.checked })}
              />
              <span>I know that, and want to go on without encryption</span>
            </label>
          </Warning>
        )}
        {field(
          'name',
          'Name',
          <input
            id={`${id}-name`}
            type="text"
            value={draft.name}
            placeholder={draft.host.trim() || 'As you want to call it'}
            {...plain}
            onChange={(event) => setDraft({ ...draft, name: event.target.value })}
          />,
        )}
        {field(
          'start',
          'First folder',
          <input
            id={`${id}-start`}
            type="text"
            value={draft.start}
            placeholder="The one that the server begins with"
            {...plain}
            onChange={(event) => setDraft({ ...draft, start: event.target.value })}
          />,
        )}

        <div className="remote-result" aria-live="polite">
          {busy && <p role="status">Connecting…</p>}
          {!busy && isTried && wrong && <p className="remote-bad">{wrong}</p>}
          {!busy && problem && <p className="remote-bad">{problem}</p>}
          {!busy && tested?.kind === 'good' && (
            <p className="remote-good">
              <CheckIcon size={16} /> {wordsOf(tested)}
            </p>
          )}
          {!busy && tested?.kind === 'certificate' && (
            <Warning>
              <strong>Is this really your server?</strong>
              <p>
                Nobody vouches for its certificate. {tested.text} Compare the fingerprint with the
                one that the owner of the server tells you.
              </p>
              <Fingerprint value={tested.fingerprint} />
              <button type="button" className="button" onClick={() => trust(tested.fingerprint)}>
                It is the same, trust it
              </button>
            </Warning>
          )}
          {!busy && tested?.kind === 'plain' && (
            <Warning>
              <strong>{wordsOf(tested)}</strong>
              <p>
                Ask its owner to turn it on. You can also choose “Not encrypted” above, if you trust
                the network.
              </p>
            </Warning>
          )}
          {!busy && (tested?.kind === 'password' || tested?.kind === 'failed') && (
            <p className="remote-bad">{wordsOf(tested)}</p>
          )}
        </div>

        <div className="modal-buttons">
          <button
            type="button"
            className="button remote-test"
            disabled={busy !== null}
            onClick={() => void run('test')}
          >
            Test the connection
          </button>
          {tested && tested.kind !== 'good' && !busy && (
            <button type="button" className="link" onClick={() => void save(draft)}>
              Save anyway
            </button>
          )}
          <button type="button" className="button" onClick={() => onDone(null)}>
            Cancel
          </button>
          <button type="submit" className="button button-main" disabled={busy !== null}>
            {server ? 'Save' : 'Connect and save'}
          </button>
        </div>
      </form>
    </Modal>
  );
}

interface AskServerProps {
  asks: Asks;
  server: KnownServer;
  isMac: boolean;
  /** False when the user did not answer. */
  onDone: (isAnswered: boolean, note?: string | null) => void;
}

/** What a server wants to know before it can be opened: the password, or whether its certificate is good. */
export function AskServer({ asks, server, isMac, onDone }: AskServerProps) {
  const [password, setPassword] = useState('');
  const [isKept, setIsKept] = useState(!server.asks);
  const [problem, setProblem] = useState('');
  const isPassword = asks.kind === 'password';
  const title = isPassword ? `Password for “${server.name}”` : `Is this really “${server.name}”?`;
  const answer = () => {
    const given = isPassword
      ? { password, isKept }
      : { fingerprint: asks.fingerprint ?? undefined };
    remoteApi.answer(asks.address, given).then(
      (note) => onDone(true, note),
      (cause) => setProblem(String(cause)),
    );
  };
  return (
    <Modal className="ask" label={title} onCancel={() => onDone(false)}>
      <form
        className="modal-inner"
        onSubmit={(event) => {
          event.preventDefault();
          answer();
        }}
      >
        <h1>{title}</h1>
        <div className="ask-text">
          {asks.text}
          {!isPassword &&
            ' Nobody vouches for the certificate of this server. Somebody else could pretend to be it, and would get your password. Compare the fingerprint with the one that its owner tells you.'}
        </div>
        {isPassword ? (
          <>
            <label className="ask-name">
              <span>
                Password of {server.user} at {server.host}
              </span>
              <input
                type="password"
                value={password}
                data-first
                autoComplete="off"
                onChange={(event) => setPassword(event.target.value)}
              />
            </label>
            <label className="ask-option">
              <input
                type="checkbox"
                checked={isKept}
                onChange={(event) => setIsKept(event.target.checked)}
              />{' '}
              Let {isMac ? 'the keychain' : 'Windows'} keep it
            </label>
          </>
        ) : (
          asks.fingerprint && <Fingerprint value={asks.fingerprint} />
        )}
        {problem && (
          <p className="remote-bad" role="alert">
            {problem}
          </p>
        )}
        <div className="modal-buttons">
          <button
            type="button"
            className="button"
            data-first={!isPassword || undefined}
            onClick={() => onDone(false)}
          >
            Cancel
          </button>
          <button type="submit" className={`button button-main${isPassword ? '' : ' ask-danger'}`}>
            {isPassword ? 'Connect' : 'It is the same, trust it'}
          </button>
        </div>
      </form>
    </Modal>
  );
}
