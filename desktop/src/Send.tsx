import { useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { api, type Entry } from './api';
import { dragOut } from './drag';
import { CloseIcon, PackIcon, RevealIcon, SendIcon } from './icons';
import { formatSize } from './kinds';
import { Badge } from './Tile';

/** WhatsApp takes no larger documents. */
const MOST_FOR_CHATS = 2e9;

interface SendProps {
  entry: Entry;
  /** The files with the parts of an assembly, as far as they were found. */
  parts: readonly Entry[];
  missing: number;
  onReveal: (entry: Entry) => void;
  onProblem: (cause: unknown) => void;
}

/** A file that can be taken with the mouse. */
function Card({ entry, about, onReveal, onProblem }: { entry: Entry; about?: string; onReveal: (entry: Entry) => void; onProblem: (cause: unknown) => void }) {
  return (
    <div className="send-card" draggable title="Drag it into another program" onDragStart={(event) => dragOut(event, entry.name, [entry.path], onProblem)}>
      <Badge name={entry.name} isFolder={false} of={entry} />
      <span className="send-name">
        <strong>{entry.name}</strong>
        <span>{[formatSize(entry.size), about].filter(Boolean).join(' · ')}</span>
      </span>
      <button type="button" className="tool" title="Show where it is" aria-label="Show where it is" onClick={() => onReveal(entry)}>
        <RevealIcon size={16} />
      </button>
    </div>
  );
}

/** The way of a file into another program: it is dragged there, an assembly also together with its parts. */
export function Send({ entry, parts, missing, onReveal, onProblem }: SendProps) {
  const [isOpen, setIsOpen] = useState(false);
  const [packed, setPacked] = useState<Entry | null>(null);
  /** How much is packed, while it is. */
  const [share, setShare] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const { path, modified } = entry;
  const files = parts.length;

  useEffect(() => {
    setPacked(null);
    setShare(null);
  }, [path, modified, files]);
  useEffect(() => {
    const heard = listen<{ path: string; share: number }>('pack', ({ payload }) => payload.path === path && setShare((now) => (now === null ? null : payload.share)));
    return () => void heard.then((end) => end());
  }, [path]);
  useEffect(() => {
    if (!isOpen) return;
    const onDown = (event: PointerEvent) => !box.current?.contains(event.target as Node) && setIsOpen(false);
    const onKey = (event: KeyboardEvent) => event.key === 'Escape' && setIsOpen(false);
    window.addEventListener('pointerdown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('pointerdown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [isOpen]);

  const pack = () => {
    setShare(0);
    api
      .pack(path, parts.map((part) => part.path))
      .then(setPacked, onProblem)
      .finally(() => setShare(null));
  };
  const largest = Math.max(entry.size, packed?.size ?? 0);
  return (
    <div ref={box} className="send">
      <button
        type="button"
        className="tool"
        draggable
        aria-pressed={isOpen}
        title="Send: drag this into another program, or click for more"
        aria-label="Send this file"
        onClick={() => setIsOpen((v) => !v)}
        onDragStart={(event) => dragOut(event, entry.name, [path], onProblem)}
      >
        <SendIcon />
      </button>
      {isOpen && (
        <section className="send-panel" aria-label="Send">
          <header>
            <h2>Send</h2>
            <button type="button" className="tool" aria-label="Close" onClick={() => setIsOpen(false)}>
              <CloseIcon size={15} />
            </button>
          </header>
          <p>Drag a file from here into WhatsApp, a mail, a folder or any other program. It gets a copy.</p>
          <Card entry={entry} about={files ? 'without its parts' : undefined} onReveal={onReveal} onProblem={onProblem} />
          {files > 0 &&
            (packed ? (
              <Card entry={packed} about={`with ${files === 1 ? 'its part' : `its ${files.toLocaleString()} parts`}`} onReveal={onReveal} onProblem={onProblem} />
            ) : share !== null ? (
              <div className="send-packing" role="progressbar" aria-label="Packing" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)}>
                <span style={{ width: `${share * 100}%` }} />
                <em>Packing… {Math.round(share * 100)}%</em>
              </div>
            ) : (
              <button type="button" className="button send-pack" onClick={pack}>
                <PackIcon size={16} /> Pack it with {files === 1 ? 'its part' : `its ${files.toLocaleString()} parts`}
              </button>
            ))}
          {files > 0 && missing > 0 && <p className="send-note">{missing === 1 ? 'One part is missing and is' : `${missing.toLocaleString()} parts are missing and are`} not in it.</p>}
          {largest > MOST_FOR_CHATS && <p className="send-note">WhatsApp only takes files of up to 2 GB.</p>}
        </section>
      )}
    </div>
  );
}
