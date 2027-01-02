import { useLayoutEffect, useRef } from 'react';

interface PieceFieldProps {
  id: string;
  label: string;
  value: string;
  pieces: readonly (readonly [piece: string, title: string])[];
  placeholder?: string;
  isWrong: boolean;
  describedBy?: string;
  onChange: (value: string) => void;
}

/** A text with pieces such as `{year}`, which a click puts where the caret is. */
export function PieceField({ id, label, value, pieces, placeholder, isWrong, describedBy, onChange }: PieceFieldProps) {
  const field = useRef<HTMLInputElement>(null);
  const caret = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (caret.current === null) return;
    field.current?.focus();
    field.current?.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  }, [value]);
  const insert = (piece: string) => {
    const from = field.current?.selectionStart ?? value.length;
    const to = field.current?.selectionEnd ?? from;
    caret.current = from + piece.length;
    onChange(value.slice(0, from) + piece + value.slice(to));
  };
  return (
    <div className="tidy-pieces-field">
      <input ref={field} id={id} type="text" aria-label={label} value={value} placeholder={placeholder} spellCheck={false} autoComplete="off" aria-invalid={isWrong || undefined} aria-describedby={describedBy} onChange={(event) => onChange(event.target.value)} />
      <div className="tidy-pieces">
        {pieces.map(([piece, title]) => (
          <button key={piece} type="button" title={title} aria-label={`Insert ${piece}: ${title}`} onClick={() => insert(piece)}>
            {piece}
          </button>
        ))}
      </div>
    </div>
  );
}
