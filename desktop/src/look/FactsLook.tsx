import type { ReactNode } from 'react';
import type { Entry } from '../entry';
import { plainName } from '../icon/kind';
import { kindOf } from '../kinds';
import { folderOf } from '../paths';
import { formatDate, formatSize } from '../state/formats';
import { Tile } from '../Tile';
import './look.css';

/** What is known of a file without reading it. */
export const factsOf = (entry: Entry): [name: string, text: string][] =>
  (
    [
      ['Kind', entry.isFolder ? 'Folder' : kindOf(entry.name).label],
      ['Size', entry.isFolder ? '' : formatSize(entry.size)],
      ['Changed', formatDate(entry.modified, 'long')],
      ['Created', formatDate(entry.created ?? 0, 'long')],
      ['Place', folderOf(entry)],
      ['Besides', [entry.isReadOnly && 'Read only', entry.isHidden && 'Hidden', entry.isLink && 'A link to another place'].filter(Boolean).join(' · ')],
    ] as [string, string][]
  ).filter(([, text]) => text);

/** For what nothing here can show: its picture or its kind, and what is known of it. */
export function FactsLook({ entry, theme, note }: { entry: Entry; theme: 'light' | 'dark'; note?: ReactNode }) {
  return (
    <div className="look-facts">
      <div className="look-facts-tile">
        <Tile entry={entry} theme={theme} />
      </div>
      <div className="look-facts-words">
        <h2>{plainName(entry)}</h2>
        {note && (
          <div className="look-facts-note" role="status">
            {note}
          </div>
        )}
        <dl>
          {factsOf(entry).map(([name, text]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
      </div>
    </div>
  );
}
