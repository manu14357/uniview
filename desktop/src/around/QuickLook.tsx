import { useCallback, useEffect, useRef, useState } from 'react';
import type { Entry } from '../entry';
import { plainName } from '../icon/kind';
import { BackIcon, CloseIcon, ForwardIcon, OpenIcon } from '../icons';
import { CompareLook } from '../look/CompareLook';
import { Look } from '../look/Look';
import { lookOf } from '../look/what';
import type { QuickLookProps } from '../props';
import { formatDate, formatSize } from '../state/formats';
import { isTyping } from '../state/keys';
import { Badge } from '../Tile';
import { Modal } from './Modal';
import './around.css';

/** Not for each file that the arrow keys pass by. */
const PASSING_MS = 140;
const STEPS: Record<string, number> = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 };

/** Whether there is something around the focus that an arrow key scrolls. */
function scrolls(from: Element | null, key: string): boolean {
  const isAcross = key === 'ArrowLeft' || key === 'ArrowRight';
  for (let element = from; element && element.closest('.quicklook-stage'); element = element.parentElement) {
    const { overflowX, overflowY } = getComputedStyle(element);
    const hasMore = isAcross ? element.scrollWidth > element.clientWidth + 1 : element.scrollHeight > element.clientHeight + 1;
    if (hasMore && /auto|scroll/.test(isAcross ? overflowX : overflowY)) return true;
  }
  return false;
}

export interface LookProps extends QuickLookProps {
  /** Two files to look at beside each other. `entry` is then one of them, and there is no next one. */
  pair?: [Entry, Entry];
}

/** What is selected, large and over the window: with the viewer, a player, as text or as what is known of it. */
export function QuickLook({ entry, siblings, theme, pair, onStep, onOpen, onClose }: LookProps) {
  const panel = useRef<HTMLDivElement>(null);
  const [settled, setSettled] = useState(entry);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(entry), PASSING_MS);
    return () => clearTimeout(timer);
  }, [entry]);
  const isSettled = settled.path === entry.path;
  const [openedAt] = useState(() => performance.now());

  const at = siblings.findIndex(({ path }) => path === entry.path);
  const step = useCallback(
    (by: number) => {
      const next = at < 0 || pair ? undefined : siblings[at + by];
      if (next) onStep(next);
    },
    [at, siblings, pair, onStep],
  );

  // What had the focus can be gone with the file before.
  useEffect(() => {
    if (panel.current && !panel.current.contains(document.activeElement)) panel.current.focus({ preventScroll: true });
  }, [entry, isSettled]);

  // At the window, as the viewer hears its keys before: those that it used are not for this.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // The very key that opened it can still be on its way to the window.
      if (event.timeStamp < openedAt) return;
      if (event.ctrlKey || event.metaKey || event.altKey || document.fullscreenElement) return;
      const focused = document.activeElement;
      if (event.key === 'Escape') {
        // The dialog would close itself. In a field it only leaves the field.
        event.preventDefault();
        if (isTyping(focused)) panel.current?.focus({ preventScroll: true });
        else onClose();
        return;
      }
      if (isTyping(focused)) return;
      if (event.key === ' ') {
        // With the keyboard, Space also presses buttons. A slider has no use for it.
        if (focused?.matches('button:focus-visible, a:focus-visible, summary:focus-visible, input:not([type="range"]):focus-visible')) return;
        event.preventDefault();
        // The key that opened it may still be down.
        if (!event.repeat) onClose();
        return;
      }
      if (event.key === 'Enter' && !pair && (focused === panel.current || focused === document.body)) {
        event.preventDefault();
        onOpen(entry);
        return;
      }
      const by = STEPS[event.key];
      if (!by || event.shiftKey || event.defaultPrevented || focused?.matches('input') || scrolls(focused, event.key)) return;
      event.preventDefault();
      step(by);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [entry, pair, step, onOpen, onClose, openedAt]);

  // What only asks for a name and a size is there at once.
  const isQuick = lookOf(entry) === 'facts';
  return (
    <Modal className="quicklook" label={pair ? `${pair[0].name} and ${pair[1].name}` : `Preview of ${entry.name}`} onCancel={onClose} closesOutside ownsKeys>
      <div ref={panel} className="quicklook-inner" tabIndex={-1} data-first>
        <header className="quicklook-bar">
          {pair ? (
            pair.map((one) => (
              <div key={one.path} className="quicklook-one">
                <Badge name={one.name} isFolder={one.isFolder} of={one} />
                <strong title={one.path}>{plainName(one)}</strong>
                <button type="button" className="button" title={`Open ${one.name}`} aria-label={`Open ${one.name}`} onClick={() => onOpen(one)}>
                  <OpenIcon size={16} /> Open
                </button>
              </div>
            ))
          ) : (
            <>
              <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
              <strong title={entry.path}>{plainName(entry)}</strong>
              <span className="quicklook-about">{[!entry.isFolder && formatSize(entry.size), formatDate(entry.modified)].filter(Boolean).join(' · ')}</span>
            </>
          )}
          {!pair && siblings.length > 1 && at >= 0 && (
            <>
              <button type="button" className="tool" title="One before (Left arrow)" aria-label="One before" aria-disabled={at === 0 || undefined} onClick={() => step(-1)}>
                <BackIcon />
              </button>
              <span className="quicklook-count">
                {(at + 1).toLocaleString()} of {siblings.length.toLocaleString()}
              </span>
              <button type="button" className="tool" title="Next one (Right arrow)" aria-label="Next one" aria-disabled={at === siblings.length - 1 || undefined} onClick={() => step(1)}>
                <ForwardIcon />
              </button>
            </>
          )}
          {!pair && (
            <button type="button" className="button" title="Open (Enter)" onClick={() => onOpen(entry)}>
              <OpenIcon size={16} /> Open
            </button>
          )}
          <button type="button" className="tool" title="Close (Space)" aria-label="Close" onClick={onClose}>
            <CloseIcon />
          </button>
        </header>
        <div className="quicklook-stage">
          {pair ? (
            <CompareLook key={pair.map(({ path, modified }) => `${path} ${modified}`).join('|')} pair={pair} theme={theme} />
          ) : isSettled || isQuick ? (
            <Look key={`${entry.path} ${entry.modified}`} entry={entry} theme={theme} />
          ) : (
            <div className="quicklook-waiting">
              <Badge name={entry.name} isFolder={entry.isFolder} size="large" of={entry} />
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
