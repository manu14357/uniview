import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode, type WheelEvent } from 'react';
import { urlOf } from '../api';
import type { Entry } from '../entry';
import { UpIcon } from '../icons';
import { plural } from '../state/formats';
import { changedPart, differenceOf } from './difference';
import { factsOf } from './FactsLook';
import { LinesIcon, OverIcon, SidesIcon } from './icons';
import { Look } from './Look';
import { compareContent, type Sameness } from './sameBytes';
import { LONGEST, readText, widestOf, type TextOf } from './text';
import { rowsOn, usePage } from './useLines';
import { hasLines, isPicture, lookOf } from './what';
import './look.css';

const LINE = 19;
/** Around the numbers of the lines. */
const NUMBER_ROOM = 20;
/** More lines than these take long to compare. */
const MOST_LINES = 200_000;

type Two<T> = readonly [T, T];
type Way = 'sides' | 'over' | 'lines';

const SAME_WORDS: Record<Sameness | 'reading', string> = {
  reading: 'Comparing…',
  same: 'Same content',
  different: 'Different content',
  'too-large': 'Too large to compare the content here',
  unknown: 'Not compared',
};

/** Two pictures over each other. What is left of the line is from the first one. */
function OverEachOther({ pair }: { pair: Two<Entry> }) {
  const [share, setShare] = useState(50);
  return (
    <div className="over" style={{ '--over': `${share}%` } as CSSProperties}>
      <img src={urlOf(pair[1])} alt={pair[1].name} draggable={false} />
      <img src={urlOf(pair[0])} alt={pair[0].name} draggable={false} className="over-first" />
      <span className="over-line" aria-hidden="true" />
      <input type="range" min={0} max={100} step={0.5} value={share} aria-label="How much of the first picture is shown" onChange={(event) => setShare(Number(event.target.value))} />
    </div>
  );
}

/** A line of one side, with the part that is different marked. */
function Side({ line, other, number, isSame }: { line: string | undefined; other: string | undefined; number: number | null; isSame: boolean }) {
  if (line === undefined || number === null) return <span className="lines-none" />;
  const shown = line.slice(0, LONGEST);
  const part = !isSame && other !== undefined ? changedPart(line, other) : null;
  return (
    <span className="lines-side" data-changed={!isSame || undefined}>
      <span className="lines-number" data-number={number + 1} aria-hidden="true" />
      <code className="lines-words">
        {part && part.to > part.from && part.to - part.from < line.length ? (
          <>
            {shown.slice(0, part.from)}
            <mark>{shown.slice(part.from, part.to)}</mark>
            {shown.slice(part.to)}
          </>
        ) : (
          shown
        )}
      </code>
    </span>
  );
}

/** Two texts beside each other, each line next to the one it was before. */
function Lines({ texts }: { texts: Two<TextOf> }) {
  const { box, ruler, page, look } = usePage();
  const [left, right] = [texts[0].lines, texts[1].lines];
  const isLong = left.length + right.length > MOST_LINES;
  const { rows, changes, isRough } = useMemo(() => differenceOf(isLong ? left.slice(0, MOST_LINES / 2) : left, isLong ? right.slice(0, MOST_LINES / 2) : right), [left, right, isLong]);
  const widest = useMemo(() => Math.max(widestOf(left), widestOf(right)), [left, right]);
  const [at, setAt] = useState(-1);
  const go = (by: number) => {
    const next = Math.min(Math.max(at + by, 0), changes.length - 1);
    setAt(next);
    box.current!.scrollTop = Math.max(changes[next] * LINE - page.height / 3, 0);
  };
  const [from, to] = rowsOn(page, LINE, rows.length);
  const digits = String(Math.max(left.length, right.length)).length;
  /** Both sides are moved together, below their own line numbers. */
  const sheet = useRef<HTMLDivElement>(null);
  const shifter = useRef<HTMLDivElement>(null);
  const beyond = Math.max(Math.ceil((widest + digits + 1) * page.letter + NUMBER_ROOM - page.width / 2), 0);
  const onWheel = (event: WheelEvent) => {
    const by = event.deltaX || (event.shiftKey ? event.deltaY : 0);
    if (by && shifter.current) shifter.current.scrollLeft += by;
  };
  const words = !changes.length ? 'No line is different' : isRough ? 'These texts have little in common' : plural(changes.length, 'difference');
  return (
    <div className="lines">
      <div className="lines-bar">
        <span role="status">
          {words}
          {(isLong || texts.some(({ isCut }) => isCut)) && ', in the beginning of these files'}
        </span>
        <button type="button" className="tool" title="Difference before" aria-label="Difference before" disabled={at <= 0} onClick={() => go(-1)}>
          <UpIcon size={16} />
        </button>
        <button type="button" className="tool lines-next" title="Next difference" aria-label="Next difference" disabled={at >= changes.length - 1} onClick={() => go(1)}>
          <UpIcon size={16} />
        </button>
      </div>
      <div ref={box} className="lines-box" tabIndex={0} role="document" aria-label="Both texts" onScroll={look} onWheel={onWheel}>
        <span ref={ruler} className="text-ruler" aria-hidden="true">
          {'0'.repeat(100)}
        </span>
        <div ref={sheet} style={{ height: rows.length * LINE, '--lines-number': `calc(${digits}ch + ${NUMBER_ROOM}px)` } as CSSProperties}>
          <div style={{ transform: `translateY(${from * LINE}px)` }}>
            {rows.slice(from, to).map((row, i) => {
              const [one, other] = [row.left === null ? undefined : left[row.left], row.right === null ? undefined : right[row.right]];
              return (
                <div key={from + i} className="lines-row" data-current={(at >= 0 && from + i === changes[at]) || undefined}>
                  <Side line={one} other={other} number={row.left} isSame={row.isSame} />
                  <Side line={other} other={one} number={row.right} isSame={row.isSame} />
                </div>
              );
            })}
          </div>
        </div>
      </div>
      {beyond > 0 && (
        <div ref={shifter} className="lines-shifter" onScroll={(event) => sheet.current?.style.setProperty('--lines-shift', `${-event.currentTarget.scrollLeft}px`)}>
          <div style={{ width: page.width + beyond }} />
        </div>
      )}
    </div>
  );
}

/** What is known of both, one below the other, with what is not the same marked. */
function BothFacts({ pair, sameness }: { pair: Two<Entry>; sameness: Sameness | 'reading' }) {
  const [one, other] = pair.map((entry) => new Map(factsOf(entry)));
  const names = ['Name', ...new Set([...one.keys(), ...other.keys()])];
  const valueOf = (side: 0 | 1, name: string) => (name === 'Name' ? pair[side].name : ((side ? other : one).get(name) ?? '–'));
  // Two dates can differ by less than is shown, and two sizes too.
  const isOther = (name: string) => (name === 'Size' ? pair[0].size !== pair[1].size : name === 'Changed' ? pair[0].modified !== pair[1].modified : valueOf(0, name) !== valueOf(1, name));
  const notes = [pair[0].size !== pair[1].size && !pair[0].isFolder && !pair[1].isFolder && `The ${pair[0].size > pair[1].size ? 'left' : 'right'} one is larger`, pair[0].modified !== pair[1].modified && `The ${pair[0].modified > pair[1].modified ? 'left' : 'right'} one is newer`].filter(Boolean);
  return (
    <div className="both">
      <p className="both-words" role="status">
        <strong data-sameness={sameness}>{SAME_WORDS[sameness]}</strong>
        {notes.length > 0 && <span>{notes.join(' · ')}</span>}
      </p>
      <table>
        <tbody>
          {names.map((name) => (
            <tr key={name} data-other={isOther(name) || undefined}>
              <th scope="row">{name}</th>
              <td>{valueOf(0, name)}</td>
              <td>{valueOf(1, name)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** Two files beside each other, and what is different in them. */
export function CompareLook({ pair, theme }: { pair: Two<Entry>; theme: 'light' | 'dark' }) {
  const [one, other] = pair;
  const isFolders = one.isFolder || other.isFolder;
  const canLieOver = !isFolders && isPicture(one.name) && isPicture(other.name);
  const canLine = !isFolders && hasLines(one.name) && hasLines(other.name);
  const [way, setWay] = useState<Way>(canLine ? 'lines' : 'sides');
  const [sameness, setSameness] = useState<Sameness | 'reading'>('reading');
  const [texts, setTexts] = useState<Two<TextOf> | 'none' | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    compareContent(pair, signal).then(
      (found) => signal.aborted || setSameness(found),
      () => signal.aborted || setSameness('unknown'),
    );
    if (canLine) {
      Promise.all([readText(one, signal), readText(other, signal)]).then(
        ([left, right]) => signal.aborted || setTexts(left && right ? [left, right] : 'none'),
        () => signal.aborted || setTexts('none'),
      );
    }
    return () => controller.abort();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- each pair has a `key` of its own

  const ways: [way: Way, label: string, icon: ReactNode][] = [
    ...(canLine && texts !== 'none' ? [['lines', 'Lines', <LinesIcon key="lines" size={16} />] as [Way, string, ReactNode]] : []),
    ['sides', 'Side by side', <SidesIcon key="sides" size={16} />],
    ...(canLieOver ? [['over', 'Over each other', <OverIcon key="over" size={16} />] as [Way, string, ReactNode]] : []),
  ];
  const shown = way === 'lines' && texts === 'none' ? 'sides' : way;
  return (
    <div className="two">
      {ways.length > 1 && (
        <div className="two-ways" role="group" aria-label="How they are compared">
          {ways.map(([key, label, icon]) => (
            <button key={key} type="button" className="chip" aria-pressed={shown === key} onClick={() => setWay(key)}>
              {icon} {label}
            </button>
          ))}
        </div>
      )}
      <div className="two-stage">
        {shown === 'over' ? (
          <OverEachOther pair={pair} />
        ) : shown === 'lines' ? (
          texts && texts !== 'none' ? (
            <Lines texts={texts} />
          ) : (
            <div className="look-waiting" role="status">
              <span className="spinner" role="img" aria-label="Comparing" />
            </div>
          )
        ) : (
          pair.map((entry, side) => (
            <div key={`${side} ${entry.path}`} className="two-side">
              {/* Two sounds at once nobody can listen to. */}
              <Look entry={entry} theme={theme} isSmall={/^(video|sound)$/.test(lookOf(entry))} />
            </div>
          ))
        )}
      </div>
      <BothFacts pair={pair} sameness={sameness} />
    </div>
  );
}
