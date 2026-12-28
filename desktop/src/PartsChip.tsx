import { useEffect, useRef, useState } from 'react';
import type { Entry } from './api';
import { CloseIcon, FolderIcon, LogoIcon, SearchIcon } from './icons';
import { collator } from './kinds';
import { Badge } from './Tile';
import type { Parts } from './useParts';

const nameOf = (path: string) => path.split(/[\\/]/).pop() || path;
const placeOf = (path: string) => path.slice(0, -nameOf(path).length - 1);
const parts = (count: number) => `${count.toLocaleString()} ${count === 1 ? 'part' : 'parts'}`;

/** Where the parts of an assembly come from, if not from beside it. */
export function PartsChip({ search, elsewhere, missing, stop, look, isAllSeen, onReveal }: Omit<Parts, 'resolveFile' | 'round'> & { onReveal: (entry: Entry) => void }) {
  const [isOpen, setIsOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!isOpen) return;
    const end = (event: Event) => {
      if (event instanceof KeyboardEvent ? event.key === 'Escape' : !box.current?.contains(event.target as Node)) setIsOpen(false);
    };
    window.addEventListener('pointerdown', end);
    window.addEventListener('keydown', end);
    return () => {
      window.removeEventListener('pointerdown', end);
      window.removeEventListener('keydown', end);
    };
  }, [isOpen]);

  if (search) {
    return (
      <div className="parts-chip parts-busy" role="status" title={search.place}>
        <SearchIcon size={14} />
        <span>
          Looking for {parts(search.wanted - search.found)} on your drives · {search.folders.toLocaleString()} folders
        </span>
        <button type="button" aria-label="Stop looking" title="Stop looking" onClick={stop}>
          <CloseIcon size={13} />
        </button>
      </div>
    );
  }
  if (!elsewhere.length && !missing.length) return null;
  const guesses = elsewhere.filter(({ way }) => way === 'guess').length;
  return (
    <div className="parts" ref={box}>
      <button type="button" className="parts-chip" aria-expanded={isOpen} data-warns={guesses > 0 || missing.length > 0 || undefined} onClick={() => setIsOpen((v) => !v)}>
        {[elsewhere.length > 0 && `${parts(elsewhere.length)} from other folders`, missing.length > 0 && `${parts(missing.length)} not found`].filter(Boolean).join(' · ')}
      </button>
      {isOpen && (
        <div className="parts-list" role="dialog" aria-label="Parts of this assembly">
          {elsewhere.length > 0 && (
            <>
              <h2>Found in other folders</h2>
              {guesses > 0 && <p>Parts marked “by name” have the right name, but nothing else shows that they belong to this assembly.</p>}
              <ul>
                {[...elsewhere]
                  .sort((a, b) => Number(b.way === 'guess') - Number(a.way === 'guess') || collator.compare(a.entry.name, b.entry.name))
                  .map(({ entry, way }) => (
                    <li key={entry.path}>
                      <button type="button" title={entry.path} onClick={() => onReveal(entry)}>
                        <strong>{entry.name}</strong>
                        {way === 'guess' && <em>by name</em>}
                        <span>{placeOf(entry.path)}</span>
                      </button>
                    </li>
                  ))}
              </ul>
            </>
          )}
          {missing.length > 0 && (
            <>
              <h2>Not found</h2>
              <p>{isAllSeen ? 'They are not where the assembly says, nor anywhere on your drives.' : 'They are not where the assembly says, nor in the place its project was moved to.'}</p>
              {!isAllSeen && (
                <button type="button" className="button parts-look" onClick={look}>
                  <SearchIcon size={15} /> Find them on my drives
                </button>
              )}
              <ul>
                {[...missing].sort(collator.compare).map((stored) => (
                  <li key={stored} title={stored}>
                    <strong>{nameOf(stored)}</strong>
                    <span>{placeOf(stored)}</span>
                  </li>
                ))}
              </ul>
            </>
          )}
        </div>
      )}
    </div>
  );
}

/** The names of the missing parts by the folders that the assembly says they are in. */
function byFolder(missing: string[]): [folder: string, names: string[]][] {
  const folders = new Map<string, string[]>();
  for (const stored of missing) folders.set(placeOf(stored), [...(folders.get(placeOf(stored)) ?? []), nameOf(stored)]);
  return [...folders].map(([folder, names]) => [folder, names.sort(collator.compare)]);
}

/** More rows than these say nothing new. */
const MOST_FOLDERS = 3;
const MOST_NAMES = 5;

/**
 * In place of the viewer's own words for an assembly of which it has no part:
 * those are for a web page, which may not look for files itself. The style
 * sheet shows it only then.
 */
export function WantedParts({ search, missing, look, stop, isAllSeen }: Pick<Parts, 'search' | 'missing' | 'look' | 'stop' | 'isAllSeen'>) {
  const folders = byFolder(missing);
  return (
    <div className="wanted">
      <section className="wanted-card" aria-label="Missing parts">
        <header>
          <span className="wanted-mark" data-busy={search !== null || undefined}>
            {search ? <SearchIcon size={24} /> : <LogoIcon size={24} />}
          </span>
          <div>
            <h2>{search ? `Looking for ${parts(search.wanted - search.found)}` : missing.length === 1 ? '1 part is missing' : `${parts(missing.length)} are missing`}</h2>
            <p>
              {search
                ? 'The model appears as soon as they are found. You can go on working.'
                : isAllSeen
                  ? 'They are on none of your drives. Copy them to this computer or connect the drive they are on, and open the assembly again.'
                  : 'This assembly keeps its parts in other files, and they are no longer where it says.'}
            </p>
          </div>
        </header>
        {search ? (
          <div className="wanted-progress">
            <span className="wanted-bar" />
            <span className="wanted-now">
              <span title={search.place}>{search.place}</span>
              <span>{search.folders.toLocaleString()} folders</span>
            </span>
          </div>
        ) : (
          <div className="wanted-list">
            {folders.slice(0, MOST_FOLDERS).map(([folder, names]) => (
              <div key={folder}>
                <p className="wanted-folder" title={folder}>
                  <FolderIcon size={15} />
                  <span>{folder || 'No folder is given'}</span>
                </p>
                <ul>
                  {names.slice(0, MOST_NAMES).map((name) => (
                    <li key={name}>
                      <Badge name={name} isFolder={false} />
                      <span>{name}</span>
                    </li>
                  ))}
                  {names.length > MOST_NAMES && <li className="wanted-more">and {(names.length - MOST_NAMES).toLocaleString()} more here</li>}
                </ul>
              </div>
            ))}
            {folders.length > MOST_FOLDERS && <p className="wanted-more">and more in {(folders.length - MOST_FOLDERS).toLocaleString()} other folders</p>}
          </div>
        )}
        <footer>
          {search ? (
            <button type="button" className="button" onClick={stop}>
              Stop
            </button>
          ) : (
            !isAllSeen && (
              <button type="button" className="button button-main" onClick={look}>
                <SearchIcon size={16} /> Find them on my drives
              </button>
            )
          )}
        </footer>
      </section>
    </div>
  );
}
