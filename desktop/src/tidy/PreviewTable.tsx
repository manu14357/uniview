import { useEffect, useState, type KeyboardEvent } from 'react';
import { ArrowIcon } from '../around/icons';
import { FolderIcon } from '../icons';
import { Dot } from '../tags/TagDots';
import type { Tag } from '../tags/tags';
import { Badge } from '../Tile';
import { useRows } from '../useRows';
import { BinIcon, PencilIcon } from './icons';
import type { TidyStep } from './plan';

/** Two lines of text. */
const ROW = 46;

const wordsOf = ({ what, shown, newName }: TidyStep) => (what === 'move' ? `${shown}${newName ? ` as ${newName}` : ''}` : shown);
const DOES: Record<TidyStep['what'], string> = { move: 'moves to', rename: 'is renamed to', trash: 'goes to the', tag: 'gets the tag' };

interface PreviewTableProps {
  steps: readonly TidyStep[];
  /** The paths that are left as they are. */
  left: ReadonlySet<string>;
  tags: readonly Tag[];
  onToggle: (paths: readonly string[], isOn: boolean) => void;
}

/** Every step, to be read and unticked before anything is done. The arrow keys go through it, and the space bar ticks. */
export function PreviewTable({ steps, left, tags, onToggle }: PreviewTableProps) {
  const rows = useRows(steps.length, { width: 0, height: ROW });
  const [at, setAt] = useState(0);
  const { ref } = rows;
  useEffect(() => ref.current?.focus(), [ref]);
  const can = steps.filter(({ problem }) => !problem);
  const on = can.filter(({ entry }) => !left.has(entry.path)).length;
  const toggle = (place: number) => {
    const step = steps[place];
    if (step && !step.problem) onToggle([step.entry.path], left.has(step.entry.path));
  };
  const go = (to: number) => {
    const next = Math.max(0, Math.min(to, steps.length - 1));
    setAt(next);
    rows.show(next);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const page = Math.max(1, Math.floor(event.currentTarget.clientHeight / ROW) - 1);
    const steps_: Record<string, number> = { ArrowDown: at + 1, ArrowUp: at - 1, PageDown: at + page, PageUp: at - page, Home: 0, End: steps.length - 1 };
    if (event.key in steps_) go(steps_[event.key]);
    else if (event.key === ' ') toggle(at);
    else if (event.key.toLowerCase() === 'a' && (event.ctrlKey || event.metaKey)) onToggle(can.map(({ entry }) => entry.path), on < can.length);
    else return;
    event.preventDefault();
  };
  return (
    <>
      <div className="tidy-heads">
        <label>
          <input
            type="checkbox"
            aria-label="All of them"
            checked={on > 0 && on === can.length}
            disabled={!can.length}
            ref={(box) => {
              if (box) box.indeterminate = on > 0 && on < can.length;
            }}
            onChange={() => onToggle(can.map(({ entry }) => entry.path), on < can.length)}
          />
          File
        </label>
        <span>What happens</span>
      </div>
      <div
        ref={ref}
        className="tidy-table"
        role="listbox"
        aria-multiselectable="true"
        aria-label="What happens to each file. The space bar ticks or unticks one."
        aria-activedescendant={`tidy-step-${at}`}
        tabIndex={0}
        onScroll={rows.onScroll}
        onKeyDown={onKeyDown}
      >
        <div role="presentation" style={{ height: rows.total }}>
          <div role="presentation" style={{ transform: `translateY(${rows.offset}px)` }}>
            {steps.slice(rows.from, rows.to).map((step, i) => {
              const place = rows.from + i;
              const { entry, from, rule, what, deed, problem } = step;
              const isOn = !problem && !left.has(entry.path);
              const words = wordsOf(step);
              return (
                <div
                  key={entry.path}
                  id={`tidy-step-${place}`}
                  className="tidy-step"
                  role="option"
                  aria-selected={isOn}
                  aria-disabled={problem ? true : undefined}
                  aria-posinset={place + 1}
                  aria-setsize={steps.length}
                  aria-label={`${entry.name} ${DOES[what]} ${words}, ${rule}${problem ? `. ${problem}` : ''}`}
                  data-at={place === at || undefined}
                  data-off={!isOn || undefined}
                  style={{ height: ROW }}
                  onClick={() => {
                    setAt(place);
                    toggle(place);
                  }}
                >
                  <input type="checkbox" checked={isOn} disabled={problem !== undefined} tabIndex={-1} readOnly aria-hidden="true" />
                  <Badge name={entry.name} isFolder={entry.isFolder} />
                  <span className="tidy-lines" title={entry.path}>
                    <span>{entry.name}</span>
                    {from && <small>{from}</small>}
                  </span>
                  <span className="tidy-sign" data-what={what}>
                    {what === 'trash' ? <BinIcon size={16} /> : what === 'rename' ? <PencilIcon size={16} /> : deed.does === 'tag' ? <Dot color={tags.find(({ id }) => id === deed.tag)?.color ?? 'var(--border-strong)'} /> : entry.isFolder ? <ArrowIcon size={16} /> : <FolderIcon size={16} />}
                  </span>
                  <span className="tidy-lines" title={problem ?? words}>
                    <span>{words}</span>
                    <small data-wrong={problem ? true : undefined}>{problem ?? rule}</small>
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </>
  );
}
