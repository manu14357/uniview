import { useLayoutEffect, useRef, useState } from 'react';
import type { AskProps, NameProps } from '../props';
import { endingAt, problemOfName } from '../state/names';
import { Modal } from './Modal';
import './around.css';

export { RenameMany } from './RenameMany';

const MOST_NAMES = 5;

/** Asks before something is done. */
export function Ask({ title, text, names = [], confirm, isDanger = false, option, onDone }: AskProps) {
  const [isTicked, setIsTicked] = useState(false);
  const cancel = () => onDone(false, isTicked);
  // One more than fits is shown instead of “and 1 more”.
  const shown = names.length > MOST_NAMES + 1 ? MOST_NAMES : names.length;
  return (
    <Modal className="ask" label={title} onCancel={cancel} closesOutside>
      <form
        className="modal-inner"
        onSubmit={(event) => {
          event.preventDefault();
          onDone(true, isTicked);
        }}
      >
        <h1>{title}</h1>
        <div className="ask-text">{text}</div>
        {shown > 0 && (
          <ul className="ask-names">
            {names.slice(0, shown).map((name, at) => (
              <li key={`${at} ${name}`} title={name}>
                {name}
              </li>
            ))}
            {names.length > shown && <li className="ask-more">and {(names.length - shown).toLocaleString()} more</li>}
          </ul>
        )}
        {option && (
          <label className="ask-option">
            <input type="checkbox" checked={isTicked} onChange={(event) => setIsTicked(event.target.checked)} /> {option}
          </label>
        )}
        <div className="modal-buttons">
          <button type="button" className="button" data-first={isDanger || undefined} onClick={cancel}>
            Cancel
          </button>
          <button type="submit" className={`button button-main${isDanger ? ' ask-danger' : ''}`} data-first={!isDanger || undefined}>
            {confirm}
          </button>
        </div>
      </form>
    </Modal>
  );
}

/** Asks for the name of something new. */
export function AskName({ title, label, first, confirm, taken, onDone }: NameProps) {
  const field = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(first);
  const problem = problemOfName(name, taken);
  useLayoutEffect(() => {
    field.current?.focus();
    field.current?.setSelectionRange(0, endingAt(first));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- only when it opens
  return (
    <Modal className="ask" label={title} onCancel={() => onDone(null)}>
      <form
        className="modal-inner"
        onSubmit={(event) => {
          event.preventDefault();
          if (!problem) onDone(name);
        }}
      >
        <h1>{title}</h1>
        <label className="ask-name">
          <span>{label}</span>
          <input ref={field} type="text" value={name} spellCheck={false} autoComplete="off" aria-invalid={problem ? true : undefined} aria-describedby="ask-problem" onChange={(event) => setName(event.target.value)} />
        </label>
        <p id="ask-problem" className="ask-problem" aria-live="polite">
          {problem}
        </p>
        <div className="modal-buttons">
          <button type="button" className="button" onClick={() => onDone(null)}>
            Cancel
          </button>
          <button type="submit" className="button button-main" disabled={problem !== ''}>
            {confirm}
          </button>
        </div>
      </form>
    </Modal>
  );
}
