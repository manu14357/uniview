import { useState } from 'react';
import { api } from '../api';
import { WarningIcon } from '../around/icons';
import { Modal } from '../around/Modal';
import { CheckIcon, CloseIcon, FolderIcon } from '../icons';
import { formatMs } from '../state/formats';
import { nearbyApi, type Ask, type NearbyState, type Transfer } from './api';
import { ComputerIcon, NearbyIcon, TrustedIcon } from './icons';
import { useNearby } from './useNearby';
import { amountOf, confirmedOf, headingOf, hereOf, isGoing, isNameUnsure, progressOf, shareOf, shareOfAll, spacedCode, titleOf } from './words';
import './nearby.css';

type Tell = (cause: unknown) => void;

export interface NearbyPanelProps {
  /** What to send. Empty to look at the settings and at what is going on. */
  paths: string[];
  onClose: () => void;
  onShow: (path: string) => void;
  onProblem: Tell;
}

/** The name of this computer. It counts when the field is left. */
function NameField({ name, onChange }: { name: string; onChange: (name: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const end = () => {
    if (typed !== null && typed.trim() !== name) onChange(typed.trim());
    setTyped(null);
  };
  return (
    <label className="nearby-row">
      <span>Name of this computer</span>
      <input
        type="text"
        value={typed ?? name}
        maxLength={40}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => setTyped(event.target.value)}
        onBlur={end}
        onKeyDown={(event) => event.key === 'Enter' && end()}
      />
    </label>
  );
}

function Others({ state, paths, onSend }: { state: NearbyState; paths: readonly string[]; onSend: (to: string) => void }) {
  if (!state.others.length) {
    return (
      <p className="nearby-none" role="status">
        Looking for other computers… UniView has to be open there, with Nearby turned on, in the same network.
      </p>
    );
  }
  return (
    <ul className="nearby-others" aria-label="Computers nearby">
      {state.others.map((other) => {
        const about = other.isTrusted ? 'You always accept files from it' : isNameUnsure(other, state) ? 'Another computer has this name too: compare the number' : '';
        const inside = (
          <>
            <ComputerIcon size={22} />
            <span>
              <strong>{other.name}</strong>
              {about && <small>{about}</small>}
            </span>
            {other.isTrusted && <TrustedIcon size={16} />}
          </>
        );
        return (
          <li key={other.id}>
            {paths.length ? (
              <button type="button" className="nearby-other" aria-label={`Send to ${other.name}${about && `. ${about}`}`} onClick={() => onSend(other.id)}>
                {inside}
              </button>
            ) : (
              <div className="nearby-other">{inside}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** The code, large. A screen reader says its digits one by one. */
function Code({ code }: { code: string }) {
  return (
    <output className="nearby-code" aria-label={`Number ${code.split('').join(' ')}`}>
      {spacedCode(code)}
    </output>
  );
}

/** Asked at the first contact: somebody else can have chosen the same name. Nothing of the files has gone out yet. */
function Compare({ transfer: { id, name, code, isOtherKey }, onProblem }: { transfer: Transfer; onProblem: Tell }) {
  const [isAnswered, setIsAnswered] = useState(false);
  const answer = (isSame: boolean) => {
    setIsAnswered(true);
    nearbyApi.confirm(id, isSame).catch(onProblem);
  };
  return (
    <div role="group" aria-label={`Is it really ${name}?`}>
      {isOtherKey && (
        <p className="nearby-warning" role="alert">
          <WarningIcon size={16} />
          <span>You know a computer named “{name}”, but this is another one. Somebody may only use its name, or UniView was set up again there. Look carefully.</span>
        </p>
      )}
      <Code code={code} />
      <p className="nearby-question">Does the other screen show the same number?</p>
      <div className="nearby-answers">
        <button type="button" className="button" disabled={isAnswered} onClick={() => answer(false)}>
          No, cancel
        </button>
        <button type="button" className="button button-main" disabled={isAnswered} onClick={() => answer(true)}>
          Yes, send
        </button>
      </div>
      <p>Nothing of your files has been sent yet, not even their names. You are asked only this once for each computer.</p>
    </div>
  );
}

function Card({ transfer, onShow, onProblem }: { transfer: Transfer; onShow: (path: string) => void; onProblem: Tell }) {
  const { id, state, code, name, problem, made, ms, isSending } = transfer;
  const isBroken = state === 'broken';
  const here = hereOf({ here: transfer.here, files: transfer.allFiles }, isSending);
  const percent = Math.round(shareOf(transfer) * 100);
  return (
    <li className="nearby-card" data-state={state}>
      <div className="nearby-title">
        {state === 'done' && (
          <span className="nearby-good">
            <CheckIcon size={16} />
          </span>
        )}
        {(state === 'failed' || state === 'refused') && (
          <span className="nearby-bad">
            <WarningIcon size={16} />
          </span>
        )}
        <strong>{titleOf(transfer)}</strong>
        {state === 'done' && made.length > 0 && (
          <button type="button" className="link" onClick={() => onShow(made[0])}>
            Show
          </button>
        )}
        {isGoing(transfer) ? (
          <button type="button" className="tool nearby-tool" title="Cancel" aria-label={`Cancel: ${titleOf(transfer)}`} onClick={() => void nearbyApi.cancel(id).catch(onProblem)}>
            <CloseIcon size={15} />
          </button>
        ) : (
          <button type="button" className="tool nearby-tool" title="Put away" aria-label={`Put away: ${titleOf(transfer)}`} onClick={() => void nearbyApi.forgetTransfer(id).catch(onProblem)}>
            <CloseIcon size={15} />
          </button>
        )}
      </div>
      {state === 'waiting' && code && (
        <>
          <Code code={code} />
          <p>{name} shows this number too, and can accept now.</p>
        </>
      )}
      {state === 'confirming' && <Compare transfer={transfer} onProblem={onProblem} />}
      {(state === 'running' || isBroken) && (
        <>
          <div className="nearby-bar" role="progressbar" aria-label={titleOf(transfer)} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
            <span style={{ width: `${shareOf(transfer) * 100}%` }} />
          </div>
          <div className="nearby-numbers">
            <span>{progressOf(transfer)}</span>
            <span>{formatMs(ms)}</span>
          </div>
          {here && <p>{here}. Only the rest is {isSending ? 'sent' : 'received'}.</p>}
        </>
      )}
      {isBroken && (
        <div className="nearby-break">
          <p role="status">
            <strong>The connection broke. Trying again…</strong>
            <span>{isSending ? 'It goes on where it stopped as soon as both are in the network again.' : `It goes on where it stopped as soon as ${name} is in the network again.`}</span>
          </p>
          {isSending && (
            <button type="button" className="button" onClick={() => void nearbyApi.tryAgain(id).catch(onProblem)}>
              Try again now
            </button>
          )}
        </div>
      )}
      {problem && state !== 'refused' && <p>{problem}</p>}
    </li>
  );
}

/** Sends files to other computers in the network, and shows what comes from them. */
export function NearbyPanel({ paths, onClose, onShow, onProblem }: NearbyPanelProps) {
  const state = useNearby();
  const [isTurning, setIsTurning] = useState(false);
  const isOn = state?.isOn ?? false;
  const turn = () => {
    if (!state) return;
    setIsTurning(true);
    nearbyApi
      .set(!isOn, state.name)
      .catch(onProblem)
      .finally(() => setIsTurning(false));
  };
  const chooseFolder = async () => {
    const folder = await api.pickFolder();
    if (folder) await nearbyApi.setFolder(folder);
  };
  const heading = headingOf(paths);
  const confirmed = state ? confirmedOf(state) : [];
  return (
    <Modal className="nearby" label={heading} onCancel={onClose} closesOutside>
      <div className="modal-inner">
        <div className="modal-head">
          <h1>{heading}</h1>
          <button type="button" className="tool" title="Close" aria-label="Close" onClick={onClose}>
            <CloseIcon size={16} />
          </button>
        </div>
        <div className="nearby-turn">
          <div>
            <strong id="nearby-turn">Nearby is {isOn ? 'on' : 'off'}</strong>
            <p>Others on this network can see the name of this computer while it is on. Files only come after you accept them, and go straight from one computer to the other, encrypted. Windows may ask once whether UniView may use the network.</p>
          </div>
          <button type="button" className="nearby-switch" role="switch" aria-checked={isOn} aria-labelledby="nearby-turn" disabled={!state || isTurning} onClick={turn} />
        </div>
        {state?.problem && (
          <p className="nearby-problem" role="alert">
            {state.problem}
          </p>
        )}
        {state && isOn && (
          <>
            <Others state={state} paths={paths} onSend={(to) => void nearbyApi.send(to, paths).catch(onProblem)} />
            {!paths.length && <p className="nearby-hint">To send something, select files or folders and choose “Send to a computer nearby”.</p>}
          </>
        )}
        {state && state.transfers.length > 0 && (
          <ul className="nearby-cards" aria-label="Sent and received">
            {[...state.transfers].reverse().map((transfer) => (
              <Card key={transfer.id} transfer={transfer} onShow={onShow} onProblem={onProblem} />
            ))}
          </ul>
        )}
        {state && (
          <div className="nearby-settings">
            <NameField name={state.name} onChange={(name) => void nearbyApi.set(isOn, name).catch(onProblem)} />
            <div className="nearby-row">
              <span>Received files go to</span>
              <span className="nearby-folder">
                <FolderIcon size={16} />
                <span title={state.folder}>{state.folder}</span>
                <button type="button" className="button" aria-label="Choose the folder for received files" onClick={() => void chooseFolder().catch(onProblem)}>
                  Choose…
                </button>
              </span>
            </div>
            {confirmed.length > 0 && (
              <div className="nearby-row">
                <span>Known computers</span>
                <ul className="nearby-trusted">
                  {confirmed.map(({ key, name, isTrusted }) => (
                    <li key={key}>
                      <span title={`Key ${key}`}>
                        {name}
                        {isTrusted && <small>always accepted</small>}
                      </span>
                      <button type="button" className="link" title="You are asked again the next time" aria-label={`Forget ${name}`} onClick={() => void nearbyApi.forgetTrusted(key).catch(onProblem)}>
                        Forget
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </div>
        )}
      </div>
    </Modal>
  );
}

function Question({ ask, onProblem }: { ask: Ask; onProblem: Tell }) {
  const [isTrusted, setIsTrusted] = useState(false);
  const [isAnswered, setIsAnswered] = useState(false);
  const answer = (isAccepted: boolean) => {
    if (isAnswered) return;
    setIsAnswered(true);
    nearbyApi.answer(ask.id, isAccepted, isAccepted && isTrusted).catch(onProblem);
  };
  const { isReady } = ask;
  const title = `${ask.name} wants to send you something`;
  const inside = ask.names.length;
  return (
    <Modal className="nearby-ask" label={title} onCancel={() => answer(false)}>
      <div className="modal-inner">
        <h1>{title}</h1>
        {isReady && (
          <>
            <p className="nearby-amount">{amountOf(ask)}</p>
            {hereOf(ask) && <p>{hereOf(ask)}. Only the rest is received.</p>}
            <ul className="nearby-names">
              {ask.names.map((name, at) => (
                <li key={`${at} ${name}`} title={name}>
                  {name}
                </li>
              ))}
              {inside === 5 && ask.files > inside && <li className="nearby-more">and more</li>}
            </ul>
          </>
        )}
        <Code code={ask.code} />
        {isReady ? (
          <>
            <p>Accept only if you expect this, and if {ask.name} shows the same number. Anyone on this network can choose any name.</p>
            <label className="nearby-tick">
              <input type="checkbox" checked={isTrusted} onChange={(event) => setIsTrusted(event.target.checked)} /> Always accept from this computer
            </label>
          </>
        ) : (
          <p>Compare this number with the other screen, and say there whether it is the same. Then you see here what comes, and can accept it.</p>
        )}
        <div className="modal-buttons">
          <button type="button" className="button" data-first disabled={isAnswered} onClick={() => answer(false)}>
            Refuse
          </button>
          {isReady && (
            <button type="button" className="button button-main" disabled={isAnswered} onClick={() => answer(true)}>
              Accept
            </button>
          )}
        </div>
      </div>
    </Modal>
  );
}

/** Asks for each request, in front of everything else. It is always there, and empty while nobody asks. */
export function NearbyAsk({ onProblem }: { onProblem: Tell }) {
  const ask = useNearby()?.asks[0];
  return ask ? <Question key={ask.id} ask={ask} onProblem={onProblem} /> : null;
}

/** A small button that is only there while something is sent or received: a trusted computer sends without a question. */
export function NearbyStatus({ onOpen }: { onOpen: () => void }) {
  const transfers = useNearby()?.transfers ?? [];
  const share = shareOfAll(transfers);
  if (share === null) return null;
  const going = transfers.filter(isGoing);
  const title = going.length === 1 ? titleOf(going[0]) : `${going.length} transfers with computers nearby`;
  return (
    <button type="button" className="nearby-status" title={title} aria-label={`${title}, ${Math.round(share * 100)} percent`} onClick={onOpen}>
      <NearbyIcon size={15} />
      <span>{Math.round(share * 100)} %</span>
    </button>
  );
}
