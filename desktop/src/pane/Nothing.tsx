import type { ChangeSettings } from '../props';
import { plural } from '../state/formats';

interface NothingProps {
  problem: string;
  /** It takes longer than a moment. */
  isWaiting: boolean;
  isReady: boolean;
  isSearch: boolean;
  /** Something is typed or chosen that leaves files out. */
  isFiltered: boolean;
  others: number;
  showsHidden: boolean;
  onSettings: ChangeSettings;
  onAgain: () => void;
  onClear: () => void;
}

/** What is said in place of files when there are none. */
export function Nothing({ problem, isWaiting, isReady, isSearch, isFiltered, others, showsHidden, onSettings, onAgain, onClear }: NothingProps) {
  const button = (label: string, run: () => void) => (
    <button
      type="button"
      className="button"
      onClick={(event) => {
        event.stopPropagation();
        run();
      }}
    >
      {label}
    </button>
  );
  if (problem) {
    return (
      <div className="nothing" role="alert">
        <strong>{isSearch ? 'The search did not work' : 'This folder cannot be shown'}</strong>
        <span>{problem}</span>
        {button('Try again', onAgain)}
      </div>
    );
  }
  if (isWaiting) {
    return (
      <div className={`nothing${isSearch ? ' pane-late' : ''}`} role="status">
        <span className="spinner" role="img" aria-label={isSearch ? 'Searching' : 'Reading'} />
      </div>
    );
  }
  // Most folders are there before anyone would read this.
  if (!isReady) return null;
  return (
    <div className="nothing" role="status">
      <strong>{isFiltered ? 'Nothing found' : others ? 'No files to show here' : 'This folder is empty'}</strong>
      {others > 0 && <span>{others === 1 ? 'One file is' : `${plural(others, 'file')} are`} of a kind that UniView cannot show.</span>}
      {isFiltered ? button('Clear the search', onClear) : others > 0 ? button('Show them', () => onSettings({ showsOthers: true })) : !showsHidden && button('Show hidden files', () => onSettings({ showsHidden: true }))}
    </div>
  );
}
