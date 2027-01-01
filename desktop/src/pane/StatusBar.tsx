import { useMemo } from 'react';
import type { Entry } from '../entry';
import type { ChangeSettings } from '../props';
import { formatMs, formatSize, plural } from '../state/formats';
import type { Settings } from '../state/settings';
import type { FolderSize, Listing } from '../types';

interface StatusBarProps {
  settings: Settings;
  onSettings: ChangeSettings;
  /** How many are shown, and how many there are. */
  shown: number;
  all: number;
  selected: readonly Entry[];
  sizes: ReadonlyMap<string, FolderSize>;
  /** Files that are left out as the viewer cannot open them. */
  others: number;
  listing: Listing | null;
  /** What a search found, when that is shown. */
  found: Listing | null;
  isSearching: boolean;
  /** Why the folders below could not be gone through. */
  searchProblem: string;
  isLoading: boolean;
  /** Folders whose size is being counted. */
  counting: { done: number; all: number } | null;
  onStopCounting: () => void;
}

/** Of all that is known: files, and folders that were counted. */
function sizeOf(selected: readonly Entry[], sizes: ReadonlyMap<string, FolderSize>): number | null {
  let sum: number | null = null;
  for (const { path, size, isFolder } of selected) {
    const own = isFolder ? sizes.get(path)?.size : size;
    if (own !== undefined) sum = (sum ?? 0) + own;
  }
  return sum;
}

/** How many files there are and are selected, and how long it took. */
export function StatusBar({ settings, onSettings, shown, all, selected, sizes, others, listing, found, isSearching, searchProblem, isLoading, counting, onStopCounting }: StatusBarProps) {
  const size = useMemo(() => sizeOf(selected, sizes), [selected, sizes]);
  const source = found ?? listing;
  return (
    <div className="foot pane-foot">
      <span className="pane-foot-counts" role="status">
        <span>
          {shown < all ? `${shown.toLocaleString('en-US')} of ${plural(all, 'item')}` : plural(shown, 'item')}
          {source?.isCut && ', and more that are not listed'}
        </span>
        {selected.length > 0 && (
          <span>
            {plural(selected.length, 'selected', 'selected')}
            {size !== null && `, ${formatSize(size, settings.sizes)}`}
          </span>
        )}
        {isSearching ? <span>Searching…</span> : isLoading && listing !== null && <span>Reading…</span>}
      </span>
      {searchProblem && <span title={searchProblem}>The folders below could not be searched</span>}
      {counting && (
        <span>
          Counting folders: {counting.done.toLocaleString('en-US')} of {counting.all.toLocaleString('en-US')}
          <button type="button" className="link" onClick={onStopCounting}>
            Stop
          </button>
        </span>
      )}
      <span className="filters-space" />
      {others > 0 && (
        <button type="button" className="link" onClick={() => onSettings({ showsOthers: true })}>
          Show {plural(others, 'other file')}
        </button>
      )}
      {settings.showsHidden && source?.entries.some(({ isHidden }) => isHidden) && (
        <button type="button" className="link" onClick={() => onSettings({ showsHidden: false })}>
          Leave out hidden files
        </button>
      )}
      {settings.showsTimes && source && !isSearching && (
        <span className="pane-foot-time" title={`Reading the disk took ${formatMs(source.readMs)} of it`}>
          {found ? `${found.entries.length.toLocaleString('en-US')} found in ${formatMs(found.totalMs)}` : `Opened in ${formatMs(source.totalMs)}`}
        </span>
      )}
    </div>
  );
}
