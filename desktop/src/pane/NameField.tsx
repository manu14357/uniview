import { useLayoutEffect, useRef, useState, type KeyboardEvent, type SyntheticEvent } from 'react';
import { endingAt, problemOfName } from '../state/names';
import type { Entry } from '../entry';
import { plainName, unseenEnding } from '../icon/kind';

/** What a name that is being changed needs. */
export interface Naming {
  /** All names in the folder. */
  taken: () => readonly string[];
  /** `goesOn`: the next name is to be changed after this one. */
  onSave: (entry: Entry, name: string, goesOn: boolean) => void;
  onEnd: () => void;
}

const stop = (event: SyntheticEvent) => event.stopPropagation();

/** Changes the name of an entry where it stands. */
export function NameField({ entry, naming }: { entry: Entry; naming: Naming }) {
  const ending = unseenEnding(entry);
  const [typed, setTyped] = useState(() => plainName(entry));
  const name = typed + ending;
  const [taken] = useState(naming.taken);
  const field = useRef<HTMLInputElement>(null);
  /** It loses the focus once more when it leaves the page. */
  const isDone = useRef(false);
  const problem = typed.trim() ? problemOfName(name, taken, entry.name) : problemOfName(typed, taken);
  useLayoutEffect(() => {
    field.current?.focus({ preventScroll: true });
    field.current?.setSelectionRange(0, ending ? typed.length : endingAt(entry.name, entry.isFolder));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- only when it begins

  const end = (isKept: boolean, goesOn = false) => {
    if (isDone.current) return;
    isDone.current = true;
    if (isKept && !problem && (name !== entry.name || goesOn)) naming.onSave(entry, name, goesOn);
    else naming.onEnd();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    event.stopPropagation();
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'Escape') end(false);
    else if (event.key === 'Enter' || event.key === 'Tab') {
      event.preventDefault();
      if (!problem) end(true, event.key === 'Tab');
    }
  };
  return (
    <span className="pane-name-field" onPointerDown={stop} onMouseDown={stop} onClick={stop} onDoubleClick={stop} onAuxClick={stop} onContextMenu={stop}>
      <input
        ref={field}
        value={typed}
        aria-label={`New name for ${plainName(entry)}`}
        aria-invalid={problem !== '' || undefined}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => setTyped(event.target.value)}
        onKeyDown={onKeyDown}
        // Another window in front is no reason to end.
        onBlur={() => document.hasFocus() && end(true)}
      />
      {problem && (
        <span className="pane-name-problem" role="alert">
          {problem}
        </span>
      )}
    </span>
  );
}
