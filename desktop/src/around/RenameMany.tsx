import { useDeferredValue, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { CloseIcon } from '../icons';
import type { RenameManyProps } from '../props';
import { plural } from '../state/formats';
import { NO_RULE, type RenameRule } from '../state/names';
import { Badge } from '../Tile';
import { useRows } from '../useRows';
import { ArrowIcon } from './icons';
import { Modal } from './Modal';
import { planRenaming, problemOfPattern } from './renaming';
import './around.css';

const ROW = 32;
const PIECES: [piece: string, title: string][] = [
  ['{name}', 'The name it has now'],
  ['{number}', 'A number that counts up'],
  ['{date}', 'The day it was last changed'],
  ['{ext}', 'The ending, without its dot'],
];
const LETTERS: [value: RenameRule['letters'], label: string][] = [
  ['keep', 'As they are'],
  ['lower', 'all small'],
  ['upper', 'ALL LARGE'],
  ['words', 'Each Word'],
];

/** A whole number. What is typed can be empty or only a minus for a moment. */
function NumberField({ label, value, least, most, onChange }: { label: string; value: number; least: number; most: number; onChange: (value: number) => void }) {
  const [text, setText] = useState(String(value));
  return (
    <label className="rename-number">
      <span>{label}</span>
      <input
        type="number"
        min={least}
        max={most}
        step={1}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          const next = Number(event.target.value);
          if (event.target.value.trim() && Number.isInteger(next) && next >= least && next <= most) onChange(next);
        }}
        onBlur={() => setText(String(value))}
      />
    </label>
  );
}

/** Renames many files by one rule. All new names are seen before anything is changed. */
export function RenameMany({ entries, taken, onDone }: RenameManyProps) {
  const [rule, setRule] = useState<RenameRule>(NO_RULE);
  const change = (part: Partial<RenameRule>) => setRule((now) => ({ ...now, ...part }));
  // Typing goes on while the names of very many files are made.
  const shown = useDeferredValue(rule);
  const plan = useMemo(() => planRenaming(entries, taken, shown), [entries, taken, shown]);
  const rows = useRows(entries.length, { width: 0, height: ROW });
  const pattern = useRef<HTMLInputElement>(null);
  const caret = useRef<number | null>(null);
  const wrong = problemOfPattern(rule);
  const noun = entries.some(({ isFolder }) => isFolder) ? 'item' : 'file';
  const [firstProblem] = plan.problems.keys();

  const insert = (piece: string) => {
    const field = pattern.current;
    const from = field?.selectionStart ?? rule.pattern.length;
    const to = field?.selectionEnd ?? from;
    caret.current = from + piece.length;
    change({ pattern: rule.pattern.slice(0, from) + piece + rule.pattern.slice(to) });
  };
  useLayoutEffect(() => {
    if (caret.current === null) return;
    pattern.current?.focus();
    pattern.current?.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  }, [rule.pattern]);

  const submit = () => {
    // Enter can come before the table is up to date.
    const { names, problems, changed } = shown === rule ? plan : planRenaming(entries, taken, rule);
    if (wrong || problems.size || !changed) return;
    onDone(entries.flatMap(({ path, name }, at) => (names[at] === name ? [] : [{ path, name: names[at] }])));
  };

  return (
    <Modal className="rename" label={`Rename ${plural(entries.length, noun)}`} onCancel={() => onDone(null)}>
      <form
        className="modal-inner rename-inner"
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <header className="modal-head">
          <h1>Rename {plural(entries.length, noun)}</h1>
          <button type="button" className="tool" title="Close" aria-label="Close" onClick={() => onDone(null)}>
            <CloseIcon />
          </button>
        </header>

        <div className="rename-fields">
          <label className="rename-field">
            <span>Find</span>
            <input data-first type="text" value={rule.find} spellCheck={false} autoComplete="off" aria-invalid={wrong ? true : undefined} onChange={(event) => change({ find: event.target.value })} />
          </label>
          <label className="rename-field">
            <span>Replace with</span>
            <input type="text" value={rule.replace} spellCheck={false} autoComplete="off" placeholder="Nothing" onChange={(event) => change({ replace: event.target.value })} />
          </label>
        </div>
        <div className="rename-ticks">
          <label>
            <input type="checkbox" checked={rule.isCaseSensitive} onChange={(event) => change({ isCaseSensitive: event.target.checked })} /> Tell large and small letters apart
          </label>
          <label title="For example (\d+) finds a number, which $1 puts back in">
            <input type="checkbox" checked={rule.isPattern} onChange={(event) => change({ isPattern: event.target.checked })} /> Regular expression
          </label>
          <label>
            <input type="checkbox" checked={rule.alsoEnding} onChange={(event) => change({ alsoEnding: event.target.checked })} /> Also the ending
          </label>
          {wrong && <span className="rename-wrong">{wrong}</span>}
        </div>

        <div className="rename-fields">
          <div className="rename-field rename-pattern">
            <label htmlFor="rename-pattern">New name</label>
            <input ref={pattern} id="rename-pattern" type="text" value={rule.pattern} spellCheck={false} autoComplete="off" placeholder="Empty: the name stays" onChange={(event) => change({ pattern: event.target.value })} />
            <div className="rename-pieces">
              {PIECES.map(([piece, title]) => (
                <button key={piece} type="button" title={title} aria-label={`Insert ${piece}: ${title}`} onClick={() => insert(piece)}>
                  {piece}
                </button>
              ))}
            </div>
          </div>
          <div className="rename-numbers">
            <NumberField label="First number" value={rule.start} least={0} most={999_999_999} onChange={(start) => change({ start })} />
            <NumberField label="Step" value={rule.step} least={1} most={100_000} onChange={(step) => change({ step })} />
            <NumberField label="Digits" value={rule.digits} least={1} most={12} onChange={(digits) => change({ digits })} />
            <label className="rename-number">
              <span>Letters</span>
              <select value={rule.letters} onChange={(event) => change({ letters: event.target.value as RenameRule['letters'] })}>
                {LETTERS.map(([value, label]) => (
                  <option key={value} value={value}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
          </div>
        </div>

        <div className="rename-heads" aria-hidden="true">
          <span>Now</span>
          <span>New</span>
        </div>
        <div ref={rows.ref} className="rename-table" role="table" aria-label="Old and new names" aria-rowcount={entries.length} tabIndex={0} onScroll={rows.onScroll}>
          <div style={{ height: rows.total }}>
            <div role="rowgroup" style={{ transform: `translateY(${rows.offset}px)` }}>
              {entries.slice(rows.from, rows.to).map((entry, place) => {
                const at = rows.from + place;
                const problem = plan.problems.get(at);
                const name = plan.names[at];
                return (
                  <div key={entry.path} className="rename-row" role="row" aria-rowindex={at + 1} style={{ height: ROW }} data-same={name === entry.name || undefined} data-wrong={problem ? true : undefined}>
                    <span role="cell" title={entry.path}>
                      <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
                      <span>{entry.name}</span>
                    </span>
                    <span role="cell" title={problem ?? name}>
                      <ArrowIcon size={14} />
                      <span>{name || '(empty)'}</span>
                      {problem && <em>{problem}</em>}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        </div>

        <footer className="modal-buttons">
          <span className="rename-sum" role="status">
            {firstProblem !== undefined ? (
              <button type="button" className="link rename-wrong" onClick={() => rows.show(firstProblem)}>
                {plan.problems.size === 1 ? '1 name cannot be used' : `${plan.problems.size.toLocaleString()} names cannot be used`}
              </button>
            ) : plan.changed === 0 ? (
              'No name changes yet'
            ) : plan.changed < entries.length ? (
              `${plural(entries.length - plan.changed, noun)} keep their name`
            ) : (
              ''
            )}
          </span>
          <button type="button" className="button" onClick={() => onDone(null)}>
            Cancel
          </button>
          <button type="submit" className="button button-main" disabled={wrong !== '' || plan.problems.size > 0 || plan.changed === 0}>
            {plan.changed ? `Rename ${plural(plan.changed, noun)}` : 'Rename'}
          </button>
        </footer>
      </form>
    </Modal>
  );
}
