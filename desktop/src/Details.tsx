import { useEffect, useMemo, useState } from 'react';
import { UniView, type ResolveFile } from '../../src';
import { partsOf, urlOf, type Entry } from './api';
import { Badge, Drawn, Tile } from './Tile';
import { plainName } from './icon/kind';
import { CopyIcon, OpenIcon, RevealIcon } from './icons';
import { canShow, formatDate, formatSize, kindOf } from './kinds';
import { Look } from './look/Look';
import { lookOf } from './look/what';
import { folderOf } from './paths';
import { isRemote } from './remote/address';
import { plural } from './state/formats';
import { Properties } from './Properties';
import { isSlow, LARGEST_QUICK, thumbnailOf, type Picture } from './thumbnails';

/** Not for each file that the arrow keys pass by. */
const PASSING_MS = 160;
/** A larger file is only read when it is opened. 3D models show their saved picture, whatever their size. */
const LARGEST_SHOWN = 60e6;

/** The picture of a large model, the same as in the list. It takes a while, which it says. */
function SlowPicture({ entry, theme }: { entry: Entry; theme: 'light' | 'dark' }) {
  const [picture, setPicture] = useState<Picture | null>();
  useEffect(() => {
    const controller = new AbortController();
    const show = (found: Picture | null) => controller.signal.aborted || setPicture(found);
    thumbnailOf(entry, theme, controller.signal, true).then(show, () => show(null));
    return () => controller.abort();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- each file has one of its own
  if (picture) {
    return (
      <span className="tile details-picture" style={{ background: picture.background }}>
        <Drawn picture={picture} />
      </span>
    );
  }
  return (
    <div className="details-slow" role="status">
      <Badge name={entry.name} isFolder={false} size="large" />
      {picture === undefined ? (
        <>
          <span className="wanted-bar" />
          <span>Drawing the picture of {formatSize(entry.size)}…</span>
        </>
      ) : (
        <span>There is no picture of this file. Open it to see the model.</span>
      )}
    </div>
  );
}

interface DetailsProps {
  entry: Entry | null;
  /** All that is selected: of several there is a sum and no picture. */
  many?: readonly Entry[];
  theme: 'light' | 'dark';
  revealLabel: string;
  onOpen: (entry: Entry) => void;
  onReveal: (entry: Entry) => void;
  onCopyPath: (entry: Entry) => void;
  onCopy: (text: string) => void;
}

/** The selected file beside the list: a look into it, and what is known of it. */
export function Details({ entry, many = [], theme, revealLabel, onOpen, onReveal, onCopyPath, onCopy }: DetailsProps) {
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
        {many.length > 1 ? (
          <span>
            <strong>{plural(many.length, 'item')} selected</strong>
            <br />
            {formatSize(many.reduce((sum, { size }) => sum + size, 0))}
            {many.some(({ isFolder }) => isFolder) && ', without what is in the folders'}
          </span>
        ) : (
          <span>Select a file to look into it</span>
        )}
      </aside>
    );
  }
  const { group } = kindOf(entry.name);
  const look = lookOf(entry);
  const isFar = isRemote(entry.path);
  /** To look into it, all of it would have to be fetched: only when it is opened. */
  const isAway = isFar || entry.isOnline === true;
  const hasLook = !isAway && (look === 'video' || look === 'sound' || look === 'text' || look === 'archive');
  const isShown = !entry.isFolder && !isAway && canShow(entry.name) && (group === 'model' || entry.size <= LARGEST_SHOWN);
  return (
    <aside className="details" aria-label="Preview">
      <div className="details-view">
        {isShown && isSettled && isSlow(entry) ? (
          <SlowPicture key={url} entry={entry} theme={theme} />
        ) : isShown && isSettled && url ? (
          <UniView key={url} file={url} fileName={entry.name} theme={theme} toolbar={false} previewImg previewLimit={LARGEST_QUICK} allowDownload={false} resolveFile={resolveFile!} />
        ) : hasLook && isSettled ? (
          <Look key={url} entry={entry} theme={theme} isSmall />
        ) : entry.isOnline && !isFar ? (
          <Tile key={url} entry={entry} theme={theme} />
        ) : (
          <Badge name={entry.name} isFolder={entry.isFolder} size="large" of={entry} />
        )}
      </div>
      <div className="details-about">
        <h2 title={entry.name}>{plainName(entry)}</h2>
        <div className="details-actions">
          <button type="button" className="button button-main" onClick={() => onOpen(entry)}>
            <OpenIcon size={16} /> Open
          </button>
          {!isFar && (
            <button type="button" className="button" title={revealLabel} aria-label={revealLabel} onClick={() => onReveal(entry)}>
              <RevealIcon size={16} />
            </button>
          )}
          <button type="button" className="button" title="Copy the path" aria-label="Copy the path" onClick={() => onCopyPath(entry)}>
            <CopyIcon size={16} />
          </button>
        </div>
        {entry.isFolder ? (
          <p className="details-folder">
            Changed {formatDate(entry.modified)}, in {folderOf(entry)}
          </p>
        ) : (
          <>
            {isAway && (
              <p className="details-folder">
                {formatSize(entry.size)}, changed {formatDate(entry.modified)}. It is not on this computer: open it or press the space bar to {isFar ? 'fetch' : 'download'} it and look into it.
              </p>
            )}
            {isSettled && !isAway && <Properties entry={entry} onCopy={onCopy} />}
          </>
        )}
      </div>
    </aside>
  );
}
