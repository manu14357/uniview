import { useState } from 'react';
import { UniView, type DocumentInfo } from '../../src';
import { urlOf, type Entry } from './api';
import { BackIcon, CopyIcon, ExternalIcon, ForwardIcon, FolderIcon, InfoIcon, RevealIcon } from './icons';
import { formatDate, formatSize, kindOf } from './kinds';
import { PartsChip, WantedParts } from './PartsChip';
import { folderOf } from './paths';
import { isRemote } from './remote/address';
import { Properties } from './Properties';
import { Send } from './Send';
import { useParts } from './useParts';

interface FileViewProps {
  entry: Entry;
  /** The files it was opened from, to go to the next one. */
  others: Entry[];
  theme: 'light' | 'dark';
  revealLabel: string;
  onStep: (entry: Entry) => void;
  onFolder: (entry: Entry) => void;
  onReveal: (entry: Entry) => void;
  onCopyPath: (entry: Entry) => void;
  onElsewhere: (entry: Entry) => void;
  hasProperties: boolean;
  onProperties: () => void;
  onCopy: (text: string) => void;
  onProblem: (cause: unknown) => void;
}

/** What a viewer calls the parts of its documents. */
function countOf({ pageCount, layers, format }: DocumentInfo): string {
  if (pageCount > 1) return `${pageCount.toLocaleString()} ${/^(xls|ods|slddrw|idw)/.test(format) ? 'sheets' : layers ? 'layouts' : /^pp/.test(format) ? 'slides' : 'pages'}`;
  return layers && layers.length > 1 ? `${layers.length} layers` : '';
}

/** A file in a tab, with all that the viewer can do. */
export function FileView({ entry, others, theme, revealLabel, onStep, onFolder, onReveal, onCopyPath, onElsewhere, hasProperties, onProperties, onCopy, onProblem }: FileViewProps) {
  const [info, setInfo] = useState<DocumentInfo | null>(null);
  const url = urlOf(entry);
  const isFar = isRemote(entry.path);
  const { resolveFile, round, ...parts } = useParts(entry);
  const at = others.findIndex(({ path }) => path === entry.path);
  const step = (by: number) => others[at + by] && onStep(others[at + by]);
  const count = info && countOf(info);
  return (
    <section className="file" aria-label={entry.name}>
      <div className="bar file-bar">
        <button type="button" className="file-place" title="Show in the files of this app" onClick={() => onFolder(entry)}>
          <FolderIcon size={16} />
          <span>{folderOf(entry)}</span>
        </button>
        <PartsChip {...parts} onReveal={onReveal} />
        <span className="file-facts">
          {[kindOf(entry.name).label, formatSize(entry.size), count, formatDate(entry.modified)].filter(Boolean).join(' · ')}
        </span>
        <div className="bar-group">
          {others.length > 1 && at >= 0 && (
            <>
              <button type="button" className="tool" title="File before (Ctrl+PageUp)" aria-label="File before" disabled={at === 0} onClick={() => step(-1)}>
                <BackIcon />
              </button>
              <span className="file-count">
                {(at + 1).toLocaleString()} of {others.length.toLocaleString()}
              </span>
              <button type="button" className="tool" title="Next file (Ctrl+PageDown)" aria-label="Next file" disabled={at === others.length - 1} onClick={() => step(1)}>
                <ForwardIcon />
              </button>
              <span className="bar-line" />
            </>
          )}
          <button type="button" className="tool" aria-pressed={hasProperties} title="Properties (Ctrl+I)" aria-label="Properties" onClick={onProperties}>
            <InfoIcon />
          </button>
          {!isFar && <Send entry={entry} parts={parts.files} missing={parts.missing.length} onReveal={onReveal} onProblem={onProblem} />}
          <button type="button" className="tool" title="Copy the path" aria-label="Copy the path" onClick={() => onCopyPath(entry)}>
            <CopyIcon />
          </button>
          {!isFar && (
            <button type="button" className="tool" title={revealLabel} aria-label={revealLabel} onClick={() => onReveal(entry)}>
              <RevealIcon />
            </button>
          )}
          <button type="button" className="tool" title="Open with its usual program" aria-label="Open with its usual program" onClick={() => onElsewhere(entry)}>
            <ExternalIcon />
          </button>
        </div>
      </div>
      <div className="file-main">
        <div className="file-stage">
          <UniView key={`${url} ${round}`} file={url} fileName={entry.name} theme={theme} allowDownload={false} resolveFile={resolveFile} onLoad={setInfo} className="file-viewer" />
          {parts.missing.length > 0 && <WantedParts {...parts} />}
        </div>
        {hasProperties && (
          <aside className="file-properties" aria-label="Properties">
            <Properties entry={entry} info={info} onCopy={onCopy} />
          </aside>
        )}
      </div>
    </section>
  );
}
