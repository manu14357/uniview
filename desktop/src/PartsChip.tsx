import { useEffect, useRef, useState } from 'react';
import type { Entry } from './api';
import { CloseIcon, SearchIcon } from './icons';
import { collator } from './kinds';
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
                  <SearchIcon size={15} /> Search all drives for them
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

/**
 * In place of the viewer's own words for an assembly of which it has no part:
 * those are for a web page, which may not look for files itself. The style
 * sheet shows it only then.
 */
export function WantedParts({ search, missing, look, isAllSeen }: Pick<Parts, 'search' | 'missing' | 'look' | 'isAllSeen'>) {
  return (
    <div className="wanted">
      <div>
        <h2>{search ? 'Looking for the parts of this assembly' : 'The parts of this assembly are not there'}</h2>
        <p>The assembly says that they are here, but these files do not exist:</p>
        <ul>
          {missing.slice(0, 12).map((stored) => (
            <li key={stored}>{stored}</li>
          ))}
          {missing.length > 12 && <li>and {(missing.length - 12).toLocaleString()} more</li>}
        </ul>
        {!search && !isAllSeen && (
          <button type="button" className="button" onClick={look}>
            <SearchIcon size={15} /> Search all drives for them
          </button>
        )}
      </div>
    </div>
  );
}
