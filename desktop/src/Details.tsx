import { useEffect, useMemo, useState } from 'react';
import { UniView, type ResolveFile } from '../../src';
import { folderOf, partsOf, urlOf, type Entry } from './api';
import { Badge } from './Tile';
import { CopyIcon, OpenIcon, RevealIcon } from './icons';
import { canShow, formatDate, formatSize, kindOf } from './kinds';

/** Not for each file that the arrow keys pass by. */
const PASSING_MS = 160;
/** A larger file is only read when it is opened. 3D models show their saved picture, whatever their size. */
const LARGEST_SHOWN = 60e6;

interface DetailsProps {
  entry: Entry | null;
  theme: 'light' | 'dark';
  revealLabel: string;
  onOpen: (entry: Entry) => void;
  onReveal: (entry: Entry) => void;
  onCopyPath: (entry: Entry) => void;
}

/** The selected file beside the list: a look into it, and what is known of it. */
export function Details({ entry, theme, revealLabel, onOpen, onReveal, onCopyPath }: DetailsProps) {
  const [settled, setSettled] = useState<Entry | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(entry), PASSING_MS);
    return () => clearTimeout(timer);
  }, [entry]);
  const isSettled = settled?.path === entry?.path;
  const url = settled && urlOf(settled);
  const resolveFile = useMemo(() => settled && (partsOf(settled) as ResolveFile), [settled]);
  if (!entry) {
    return (
      <aside className="details details-empty" aria-label="Preview">
        <span>Select a file to look into it</span>
      </aside>
    );
  }
  const { group, label } = kindOf(entry.name);
  const isShown = !entry.isFolder && canShow(entry.name) && (group === 'model' || entry.size <= LARGEST_SHOWN);
  return (
    <aside className="details" aria-label="Preview">
      <div className="details-view">
        {isShown && isSettled && url ? (
          <UniView key={url} file={url} fileName={entry.name} theme={theme} toolbar={false} previewImg allowDownload={false} resolveFile={resolveFile!} />
        ) : (
          <Badge name={entry.name} isFolder={entry.isFolder} size="large" />
        )}
      </div>
      <div className="details-about">
        <h2 title={entry.name}>{entry.name}</h2>
        <dl>
          <dt>Kind</dt>
          <dd>{entry.isFolder ? 'Folder' : label}</dd>
          {!entry.isFolder && (
            <>
              <dt>Size</dt>
              <dd>{formatSize(entry.size)}</dd>
            </>
          )}
          <dt>Changed</dt>
          <dd>{formatDate(entry.modified)}</dd>
          <dt>Place</dt>
          <dd className="details-path">{folderOf(entry)}</dd>
        </dl>
        <div className="details-actions">
          <button type="button" className="button button-main" onClick={() => onOpen(entry)}>
            <OpenIcon size={16} /> Open
          </button>
          <button type="button" className="button" title={revealLabel} aria-label={revealLabel} onClick={() => onReveal(entry)}>
            <RevealIcon size={16} />
          </button>
          <button type="button" className="button" title="Copy the path" aria-label="Copy the path" onClick={() => onCopyPath(entry)}>
            <CopyIcon size={16} />
          </button>
        </div>
      </div>
    </aside>
  );
}
