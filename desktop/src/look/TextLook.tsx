import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type KeyboardEvent } from 'react';
import type { Entry } from '../entry';
import { CloseIcon, SearchIcon } from '../icons';
import { formatSize } from '../state/formats';
import { coloursOf, piecesOf, type Piece, type Token } from './colours';
import { FactsLook } from './FactsLook';
import { WrapIcon } from './icons';
import { breaksOf, findIn, isBefore, LONGEST, MOST_READ, readText, textBetween, widestOf, type Found, type Spot, type TextOf } from './text';
import { rowAt, usePage } from './useLines';
import './look.css';

const LINE = 19;
const SMALL_LINE = 17;
/** Around the numbers of the lines, and beside the text. */
const ROOM = 34;
/** Beside the list only the beginning is read. */
const MOST_SMALL = 128 * 1024;
const NO_BREAKS = [0];

/** As it was chosen last, until the app is closed. */
let wrapsLast = false;

/** The place of an end of the selection in the text, or `null` when it is not in it. */
function spotOf(box: HTMLElement, node: Node | null, offset: number): Spot | null {
  const row = (node instanceof Element ? node : node?.parentElement)?.closest<HTMLElement>('[data-line]');
  if (!node || !row || !box.contains(row)) return null;
  const words = row.querySelector('code')!;
  const range = document.createRange();
  range.setStart(words, 0);
  // In the number of the line, or behind it.
  if (!words.contains(node)) return { line: Number(row.dataset.line), at: 0 };
  range.setEnd(node, offset);
  return { line: Number(row.dataset.line), at: range.toString().length };
}

interface Chosen {
  /** Where the selection was begun, and where it is now. */
  anchor: Spot;
  focus: Spot;
}

interface TextLinesProps {
  text: TextOf;
  entry: Entry;
  isSmall: boolean;
}

/** The lines of a text. Only those on the screen are in the page, and the ones where a selection begins and ends. */
function TextLines({ text: { lines, isCut }, entry, isSmall }: TextLinesProps) {
  const { box, ruler, page, look } = usePage();
  const [wraps, setWraps] = useState(wrapsLast);
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [isAll, setIsAll] = useState(false);
  const [isFinding, setIsFinding] = useState(false);
  const [words, setWords] = useState('');
  const [at, setAt] = useState(0);
  const field = useRef<HTMLInputElement>(null);
  const line = isSmall ? SMALL_LINE : LINE;
  const digits = String(lines.length).length;

  // ── Where each line is ───────────────────────────────────────────────────

  const isWrapped = wraps && page.letter > 0;
  const columns = isWrapped ? Math.max(Math.floor((page.width - ROOM) / page.letter) - digits - 1, 10) : 0;
  const starts = useMemo(() => {
    const all = new Float64Array(lines.length + 1);
    for (let i = 0; i < lines.length; i++) all[i + 1] = all[i] + line * (columns ? breaksOf(lines[i].slice(0, LONGEST), columns).length : 1);
    return all;
  }, [lines, columns, line]);
  const widest = useMemo(() => widestOf(lines), [lines]);

  // The same line stays at the top when the lines are wrapped in another way.
  const placed = useRef({ starts, top: 0 });
  useLayoutEffect(() => {
    const before = placed.current;
    const element = box.current!;
    if (before.starts !== starts && before.starts.length === starts.length) element.scrollTop = starts[rowAt(before.starts, before.top)];
    placed.current = { starts, top: element.scrollTop };
    look();
  }, [starts, box, look]);

  // ── Colours ──────────────────────────────────────────────────────────────

  const colours = useMemo(() => coloursOf(entry.name), [entry.name]);
  /** What each line begins in, as far as it is known. */
  const states = useMemo<number[]>(() => [0], [lines, colours]); // eslint-disable-line react-hooks/exhaustive-deps -- with each of them it begins anew
  const tokensOf = (index: number): Token[] => {
    for (let i = states.length - 1; i < index; i++) states.push(colours(lines[i].slice(0, LONGEST), states[i]).state);
    return colours(lines[index].slice(0, LONGEST), states[index]).tokens;
  };

  // ── Selecting and copying ────────────────────────────────────────────────

  /** The line that stands for all of them: most are not in the page. */
  const stand = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const onChange = () => {
      const selection = document.getSelection();
      const element = box.current;
      if (!selection || !element) return;
      const [anchor, focus] = [spotOf(element, selection.anchorNode, selection.anchorOffset), spotOf(element, selection.focusNode, selection.focusOffset)];
      // Nobody selects the element itself with the pointer.
      setIsAll(stand.current !== null && selection.anchorNode === stand.current);
      setChosen(anchor && focus && !selection.isCollapsed ? { anchor, focus } : null);
    };
    document.addEventListener('selectionchange', onChange);
    return () => document.removeEventListener('selectionchange', onChange);
  }, [box]);
  const onCopy = (event: ClipboardEvent) => {
    if (!isAll && !chosen) return;
    event.preventDefault();
    const whole: [Spot, Spot] = [{ line: 0, at: 0 }, { line: lines.length - 1, at: lines[lines.length - 1].length }];
    const [from, to] = isAll || !chosen ? whole : isBefore(chosen.anchor, chosen.focus) ? [chosen.anchor, chosen.focus] : [chosen.focus, chosen.anchor];
    event.clipboardData.setData('text/plain', textBetween(lines, from, to));
  };

  // ── Finding ──────────────────────────────────────────────────────────────

  const found = useMemo(() => (isFinding ? findIn(lines, words) : []), [lines, words, isFinding]);
  const marks = useMemo(() => {
    const byLine = new Map<number, (Found & { found: number })[]>();
    found.forEach((one, number) => {
      const own = byLine.get(one.line);
      if (own) own.push({ ...one, found: number });
      else byLine.set(one.line, [{ ...one, found: number }]);
    });
    return byLine;
  }, [found]);
  const show = (number: number) => {
    const one = found[number] as Found | undefined;
    const element = box.current!;
    setAt(number);
    if (!one) return;
    const top = starts[one.line] + (columns ? Math.floor(one.from / columns) * line : 0);
    if (top < element.scrollTop || top + line * 2 > element.scrollTop + element.clientHeight) element.scrollTop = Math.max(top - element.clientHeight / 3, 0);
    const left = one.from * page.letter;
    if (!columns && (left < element.scrollLeft || one.to * page.letter + ROOM + (digits + 1) * page.letter > element.scrollLeft + element.clientWidth)) element.scrollLeft = Math.max(left - element.clientWidth / 3, 0);
  };
  const step = (by: number) => found.length && show((at + by + found.length) % found.length);
  useEffect(() => {
    if (found.length) show(0);
  }, [found]); // eslint-disable-line react-hooks/exhaustive-deps -- only when something else is looked for
  const find = () => {
    setIsFinding(true);
    requestAnimationFrame(() => field.current?.select());
  };
  const findRef = useRef(find);
  findRef.current = find;
  useEffect(() => {
    // Beside the list these keys look for files.
    if (isSmall) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== 'f') return;
      event.preventDefault();
      findRef.current();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [isSmall]);
  const leaveFinding = () => {
    setIsFinding(false);
    box.current?.focus({ preventScroll: true });
  };
  const onFieldKey = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' && event.key !== 'Enter') return;
    event.preventDefault();
    // Escape would also close all of it.
    event.stopPropagation();
    if (event.key === 'Escape') leaveFinding();
    else step(event.shiftKey ? -1 : 1);
  };

  const onBoxKey = (event: KeyboardEvent) => {
    const { key } = event;
    if ((event.ctrlKey || event.metaKey) && key.toLowerCase() === 'a' && !event.altKey && !event.shiftKey) {
      event.preventDefault();
      // Something has to be selected, or the page does not copy.
      stand.current = box.current!.querySelector('code');
      if (!stand.current) return;
      document.getSelection()?.selectAllChildren(stand.current);
      setIsAll(true);
    }
  };

  // ── What is in the page ──────────────────────────────────────────────────

  const from = Math.max(rowAt(starts, page.top) - 6, 0);
  const to = Math.min(rowAt(starts, page.top + page.height) + 7, lines.length);
  const shown: number[] = [];
  for (let index = from; index < to; index++) shown.push(index);
  // A selection ends when the lines where it begins are taken out of the page.
  const ends = chosen ? [chosen.anchor.line, chosen.focus.line].filter((index, i, all) => (index < from || index >= to) && index < lines.length && all.indexOf(index) === i) : [];
  const rows = [...shown, ...ends].sort((a, b) => a - b);

  const draw = (piece: Piece, key: number) =>
    piece.found !== undefined ? (
      <mark key={key} data-current={piece.found === at || undefined} data-part={piece.part}>
        {piece.text}
      </mark>
    ) : piece.part ? (
      <span key={key} data-part={piece.part}>
        {piece.text}
      </span>
    ) : (
      piece.text
    );

  return (
    <div className="text" data-small={isSmall || undefined} data-own-keys>
      <div className="text-tools">
        {isFinding ? (
          <div className="text-find" role="search">
            <input ref={field} type="text" value={words} placeholder="Find in the text" aria-label="Find in the text" spellCheck={false} onChange={(event) => setWords(event.target.value)} onKeyDown={onFieldKey} />
            <span role="status">{words ? (found.length ? `${(at + 1).toLocaleString('en-US')} of ${found.length.toLocaleString('en-US')}` : 'Not found') : ''}</span>
            <button type="button" className="tool" title="Close (Escape)" aria-label="Close" onClick={leaveFinding}>
              <CloseIcon size={14} />
            </button>
          </div>
        ) : (
          !isSmall && (
            <button type="button" className="tool" title="Find (Ctrl+F)" aria-label="Find" onClick={find}>
              <SearchIcon size={16} />
            </button>
          )
        )}
        <button
          type="button"
          className="tool"
          title="Wrap long lines"
          aria-label="Wrap long lines"
          aria-pressed={wraps}
          onClick={() => {
            wrapsLast = !wraps;
            setWraps(!wraps);
          }}
        >
          <WrapIcon size={16} />
        </button>
      </div>
      <div
        ref={box}
        className="text-box"
        tabIndex={0}
        role="document"
        aria-label={`Text of ${entry.name}`}
        data-all={isAll || undefined}
        onScroll={() => {
          placed.current.top = box.current!.scrollTop;
          look();
        }}
        onKeyDown={onBoxKey}
        onCopy={onCopy}
      >
        <span ref={ruler} className="text-ruler" aria-hidden="true">
          {'0'.repeat(100)}
        </span>
        <div className="text-sheet" style={{ height: starts[lines.length] + line, minWidth: columns ? undefined : `calc(${widest + digits + 1}ch + ${ROOM}px)` }}>
          {rows.map((index) => {
            const whole = lines[index];
            const letters = whole.slice(0, LONGEST);
            const tokens = tokensOf(index);
            const breaks = columns ? breaksOf(letters, columns) : NO_BREAKS;
            return (
              <div key={index} className="text-line" data-line={index} style={{ top: starts[index] }}>
                <span className="text-number" aria-hidden="true" style={{ width: `calc(${digits + 1}ch + 12px)` }} data-number={index + 1} />
                <code>
                  {breaks.map((start, i) => (
                    <span key={start} className="text-row">
                      {piecesOf(letters, start, breaks[i + 1] ?? letters.length, tokens, marks.get(index)).map(draw)}
                    </span>
                  ))}
                </code>
                {whole.length > LONGEST && <em className="text-more">… {(whole.length - LONGEST).toLocaleString('en-US')} more letters in this line</em>}
              </div>
            );
          })}
        </div>
      </div>
      {isCut && <div className="text-note">This is the beginning of the file, which has {formatSize(entry.size)}.</div>}
    </div>
  );
}

/** Source code and other text that the viewer does not know. What turns out to be no text shows its facts. */
export function TextLook({ entry, theme, isSmall = false }: { entry: Entry; theme: 'light' | 'dark'; isSmall?: boolean }) {
  const [text, setText] = useState<TextOf | null | undefined>();
  const [problem, setProblem] = useState('');
  const { path, modified } = entry;
  useEffect(() => {
    const controller = new AbortController();
    setText(undefined);
    setProblem('');
    readText(entry, controller.signal, isSmall ? MOST_SMALL : MOST_READ).then(
      (found) => controller.signal.aborted || setText(found),
      (cause) => controller.signal.aborted || setProblem(cause instanceof Error && !(cause instanceof TypeError) ? cause.message : 'The file could not be read.'),
    );
    return () => controller.abort();
  }, [path, modified, isSmall]); // eslint-disable-line react-hooks/exhaustive-deps -- the rest of an entry changes nothing here
  if (text) return <TextLines text={text} entry={entry} isSmall={isSmall} />;
  if (text === undefined && !problem) {
    return (
      <div className="look-waiting" role="status">
        <span className="spinner" role="img" aria-label="Reading" />
      </div>
    );
  }
  return <FactsLook entry={entry} theme={theme} note={problem || 'This file has no text that could be shown.'} />;
}
