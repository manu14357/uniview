import { useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from 'react';
import { CheckIcon, FolderIcon } from '../icons';
import type { Column } from '../state/settings';
import { ACCENTS, COLUMNS, type Option } from './list';

/** One setting: what it is at the left, how to change it at the right, and for some more below. */
export function Row({ label, text, isOff, below, children }: { label: string; text: ReactNode; isOff?: boolean; below?: ReactNode; children?: ReactNode }) {
  return (
    <div className="settings-page-row" data-off={isOff || undefined}>
      <div className="settings-page-words">
        <strong>{label}</strong>
        <p>{text}</p>
      </div>
      {children && <div className="settings-page-control">{children}</div>}
      {below && <div className="settings-page-below">{below}</div>}
    </div>
  );
}

interface FieldProps<Value> {
  label: string;
  value: Value;
  isOff?: boolean;
  onChange: (value: Value) => void;
}

export function Switch({ label, value, isOff, onChange }: FieldProps<boolean>) {
  return <button type="button" className="settings-page-switch" role="switch" aria-checked={value} aria-label={label} disabled={isOff} onClick={() => onChange(!value)} />;
}

const STEPS: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

/** One of a few. Like all such groups it is one stop for Tab, and the arrows choose. */
function OneOf({ label, value, isOff, onChange, options, className, children }: FieldProps<string> & { options: readonly Option[]; className: string; children: (option: Option, isChosen: boolean) => ReactNode }) {
  const group = useRef<HTMLDivElement>(null);
  const chosen = Math.max(
    options.findIndex((option) => option.value === value),
    0,
  );
  const onKeyDown = (event: KeyboardEvent) => {
    const by = STEPS[event.key];
    if (!by || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const next = (chosen + by + options.length) % options.length;
    onChange(options[next].value);
    group.current?.querySelectorAll('button')[next]?.focus();
  };
  return (
    <div ref={group} className={className} role="radiogroup" aria-label={label} onKeyDown={onKeyDown}>
      {options.map((option, at) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={option.value === value}
          aria-label={option.label}
          title={className === 'settings-page-colours' ? option.label : undefined}
          tabIndex={at === chosen ? 0 : -1}
          disabled={isOff}
          onClick={() => onChange(option.value)}
        >
          {children(option, option.value === value)}
        </button>
      ))}
    </div>
  );
}

export function Choice({ options, ...field }: FieldProps<string> & { options: readonly Option[] }) {
  return (
    <OneOf {...field} options={options} className="settings-page-choice">
      {(option) => option.label}
    </OneOf>
  );
}

export function ColourField(field: FieldProps<string>) {
  // A colour from a file of settings can be another one.
  const isKnown = ACCENTS.some(({ value }) => value === field.value);
  const options = isKnown ? ACCENTS : [...ACCENTS, { value: field.value, label: `Your colour ${field.value}` }];
  return (
    <OneOf {...field} options={options} className="settings-page-colours">
      {({ value }, isChosen) => (
        <span className="settings-page-colour" style={value ? ({ '--settings-page-colour': value } as CSSProperties) : undefined}>
          {isChosen && <CheckIcon size={15} />}
        </span>
      )}
    </OneOf>
  );
}

export function NumberField({ label, value, isOff, onChange, least, most, step, unit }: FieldProps<number> & { least: number; most: number; step: number; unit: string }) {
  /** What is being typed, which on the way need not be a good number. */
  const [typed, setTyped] = useState<string | null>(null);
  const change = (to: number) => {
    setTyped(null);
    onChange(Math.min(Math.max(Math.round(to), least), most));
  };
  const end = () => {
    const number = Number(typed);
    if (typed?.trim() && Number.isFinite(number)) change(number);
    else setTyped(null);
  };
  return (
    <div className="settings-page-number">
      <button type="button" aria-label={`${label}: less`} disabled={isOff || value <= least} onClick={() => change(value - step)}>
        −
      </button>
      <input
        type="text"
        inputMode="numeric"
        aria-label={`${label}, ${unit === '%' ? 'percent' : unit}, from ${least} to ${most}`}
        disabled={isOff}
        value={typed ?? String(value)}
        onChange={(event) => setTyped(event.target.value)}
        onBlur={end}
        onKeyDown={(event) => {
          if (event.key === 'Enter') end();
          else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
            event.preventDefault();
            change(value + (event.key === 'ArrowUp' ? step : -step));
          }
        }}
      />
      <span>{unit}</span>
      <button type="button" aria-label={`${label}: more`} disabled={isOff || value >= most} onClick={() => change(value + step)}>
        +
      </button>
    </div>
  );
}

export function FolderField({ label, value, isOff, onPick }: { label: string; value: string; isOff?: boolean; onPick: () => void }) {
  return (
    <div className="settings-page-folder">
      <FolderIcon size={16} />
      <span title={value || undefined}>{value || 'No folder yet'}</span>
      <button type="button" className="button" aria-label={`${label}: choose`} disabled={isOff} onClick={onPick}>
        Choose…
      </button>
    </div>
  );
}

export function ColumnsField({ label, value, isOff, onChange }: FieldProps<Column[]>) {
  const turn = (column: Column) => onChange(COLUMNS.map((option) => option.value).filter((other) => (other === column ? !value.includes(other) : value.includes(other))));
  return (
    <div className="settings-page-columns" role="group" aria-label={label}>
      {COLUMNS.map((column) => (
        <label key={column.value}>
          <input type="checkbox" checked={value.includes(column.value)} disabled={isOff} onChange={() => turn(column.value)} />
          {column.label}
        </label>
      ))}
    </div>
  );
}

/** A button for something that is done once, and then says so. */
export function OnceButton({ label, done, isOff, run, onProblem }: { label: string; done: string; isOff?: boolean; run: () => unknown; onProblem: (cause: unknown) => void }) {
  const [isDone, setIsDone] = useState(false);
  const start = () => void Promise.resolve().then(run).then(() => setIsDone(true), onProblem);
  return (
    <button type="button" className="button" disabled={isOff || isDone} onClick={start}>
      {isDone ? (
        <>
          <CheckIcon size={16} /> {done}
        </>
      ) : (
        label
      )}
    </button>
  );
}
