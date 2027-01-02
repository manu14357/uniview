import { useLayoutEffect, useRef, useState } from 'react';
import { Modal } from '../around/Modal';
import { textsOf } from '../around/TabStrip';
import { plural } from '../state/formats';
import { goodName, LONGEST_NAME, named, problemOfGroup, type TabGroup } from '../state/groups';
import type { Tab } from '../types';
import './groups.css';

const MOST_SHOWN = 6;

interface GroupsDialogProps {
  groups: readonly TabGroup[];
  /** What is saved; not for another name. */
  tabs: readonly Tab[];
  /** The one that gets another name; `null` to save the tabs as a new one. */
  group: TabGroup | null;
  onDone: (name: string | null) => void;
}

/** Asks for the name of a group, and shows what is in it. */
export function GroupsDialog({ groups, tabs, group, onDone }: GroupsDialogProps) {
  const field = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(group?.name ?? '');
  const problem = problemOfGroup(groups, name, group ?? undefined);
  const same = group ? undefined : named(groups, name);
  const shown = group?.tabs.all ?? tabs;
  useLayoutEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);
  const title = group ? `Rename “${group.name}”` : `Save ${plural(shown.length, 'tab')} as a group`;
  return (
    <Modal className="ask" label={title} onCancel={() => onDone(null)}>
      <form
        className="modal-inner"
        onSubmit={(event) => {
          event.preventDefault();
          if (!problem) onDone(goodName(name));
        }}
      >
        <h1>{title}</h1>
        <label className="ask-name">
          <span>Name of the group</span>
          <input ref={field} type="text" value={name} maxLength={LONGEST_NAME} spellCheck={false} autoComplete="off" aria-describedby="groups-problem" onChange={(event) => setName(event.target.value)} />
        </label>
        <ul className="ask-names">
          {shown.slice(0, MOST_SHOWN).map((tab) => {
            const { name: label, title: place } = textsOf(tab);
            return (
              <li key={tab.id} title={place}>
                {label}
              </li>
            );
          })}
          {shown.length > MOST_SHOWN && <li className="ask-more">and {shown.length - MOST_SHOWN} more</li>}
        </ul>
        {/* An empty field needs no word about it: the button waits for one. */}
        <p id="groups-problem" className="ask-problem" aria-live="polite" data-note={same ? true : undefined}>
          {same ? `These tabs take the place of those in “${same.name}”.` : goodName(name) ? problem : ''}
        </p>
        <div className="modal-buttons">
          <button type="button" className="button" onClick={() => onDone(null)}>
            Cancel
          </button>
          <button type="submit" className="button button-main" disabled={problem !== ''}>
            {group ? 'Rename' : same ? 'Replace' : 'Save'}
          </button>
        </div>
      </form>
    </Modal>
  );
}
