import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { flushSync } from 'react-dom';
import { CheckIcon, FolderIcon, SearchIcon } from '../icons';
import type { PaletteProps } from '../props';
import { choicesOf, findChoices, usedNext, type Choice } from './finding';
import { Modal } from './Modal';
import './around.css';

const KEPT = 'palette';
const PAGE = 8;

function usedOnes(): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(KEPT) ?? '[]');
    return Array.isArray(kept) ? kept.filter((id) => typeof id === 'string') : [];
  } catch {
    return [];
  }
}

/** A text with the letters that were found. */
function marked(text: string, at: number[]): ReactNode {
  if (!at.length) return text;
  const isFound = new Set(at);
  const pieces: { text: string; isFound: boolean }[] = [];
  Array.from(text).forEach((letter, place) => {
    const last = pieces.at(-1);
    if (last && last.isFound === isFound.has(place)) last.text += letter;
    else pieces.push({ text: letter, isFound: isFound.has(place) });
  });
  return pieces.map((piece, place) => (piece.isFound ? <mark key={place}>{piece.text}</mark> : <span key={place}>{piece.text}</span>));
}

export function Palette({ actions, places, onGo, onClose }: PaletteProps) {
  const [words, setWords] = useState('');
  const [active, setActive] = useState(0);
  const [used] = useState(usedOnes);
  const list = useRef<HTMLDivElement>(null);
  const choices = useMemo(() => choicesOf(actions, places), [actions, places]);
  const { hits, recent } = useMemo(() => findChoices(choices, words, used), [choices, words, used]);
  const at = Math.min(active, hits.length - 1);

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [at, hits]);

  const choose = ({ id, action, path }: Choice) => {
    if (action?.isOff) return;
    localStorage.setItem(KEPT, JSON.stringify(usedNext(used, id)));
    // First gone: what is done now may take the focus.
    flushSync(onClose);
    if (action) action.run();
    else if (path !== undefined) onGo(path);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const last = hits.length - 1;
    if (event.key === 'ArrowDown') setActive(at >= last ? 0 : at + 1);
    else if (event.key === 'ArrowUp') setActive(at <= 0 ? last : at - 1);
    else if (event.key === 'PageDown') setActive(Math.min(at + PAGE, last));
    else if (event.key === 'PageUp') setActive(Math.max(at - PAGE, 0));
    else if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
      if (hits[at]) choose(hits[at].choice);
    } else return;
    event.preventDefault();
  };
  /** Above the first row of a part. */
  const headOf = (row: number) => {
    if (words.trim()) return null;
    if (row === 0 && recent > 0) return 'Used last';
    if (row === recent) return hits[row].choice.action ? 'Commands' : 'Places';
    return row > recent && hits[row].choice.path !== undefined && hits[row - 1].choice.path === undefined ? 'Places' : null;
  };
  return (
    <Modal className="palette" label="All commands" onCancel={onClose} closesOutside>
      <div className="palette-inner">
        <div className="palette-field">
          <SearchIcon />
          <input
            data-first
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={hits[at] ? `palette-${at}` : undefined}
            aria-label="Find a command or a place"
            placeholder="Find a command or a place, or type a path"
            spellCheck={false}
            autoComplete="off"
            value={words}
            onChange={(event) => {
              setWords(event.target.value);
              setActive(0);
            }}
            onKeyDown={onKeyDown}
          />
        </div>
        <div ref={list} id="palette-list" className="palette-list" role="listbox" aria-label="Commands and places">
          {hits.map(({ choice, marks, aboutMarks }, row) => {
            const { action } = choice;
            const head = headOf(row);
            return (
              <div key={choice.id} role="presentation">
                {head && (
                  <div className="palette-head" role="presentation">
                    {head}
                  </div>
                )}
                <div
                  id={`palette-${row}`}
                  className="palette-row"
                  role="option"
                  aria-selected={row === at}
                  aria-disabled={action?.isOff || undefined}
                  // The list also moves below a pointer that rests.
                  onPointerMove={(event) => (event.movementX !== 0 || event.movementY !== 0) && setActive(row)}
                  // The field keeps the focus.
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => choose(choice)}
                >
                  <span className="palette-icon">{action ? action.icon : <FolderIcon size={16} />}</span>
                  <span className="palette-label">{marked(choice.label, marks)}</span>
                  {choice.about && <span className="palette-about">{marked(choice.about, aboutMarks)}</span>}
                  {action?.isOn && (
                    <span className="palette-on">
                      <CheckIcon size={15} />
                    </span>
                  )}
                  {action?.keys && <kbd>{action.keys}</kbd>}
                </div>
              </div>
            );
          })}
          {!hits.length && <p className="palette-nothing">Nothing is called that. Try fewer letters.</p>}
        </div>
      </div>
    </Modal>
  );
}
