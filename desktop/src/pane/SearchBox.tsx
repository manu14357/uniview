import type { KeyboardEvent, RefObject } from 'react';
import { CloseIcon, SearchIcon } from '../icons';
import type { Action } from '../types';
import { FilterIcon } from './icons';
import { MenuButton, type ShowMenu } from './MenuButton';
import { CONDITIONS, valueOf, withValue } from './searchWords';

interface SearchBoxProps {
  field: RefObject<HTMLInputElement>;
  words: string;
  onWords: (words: string) => void;
  /** Also in all folders below. */
  isBelow: boolean;
  onBelow: (isBelow: boolean) => void;
  /** To what was found: the keys go to the files. */
  onLeave: (isToFirst: boolean) => void;
  showMenu: ShowMenu;
}

/** Finds files while it is typed into. */
export function SearchBox({ field, words, onWords, isBelow, onBelow, onLeave, showMenu }: SearchBoxProps) {
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'Escape') {
      if (words) onWords('');
      else onLeave(false);
    } else if (event.key === 'Enter' || event.key === 'ArrowDown') onLeave(true);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const conditions = (): Action[] => [
    ...CONDITIONS.flatMap(({ condition, choices }, group) => {
      const now = valueOf(words, condition);
      return choices.map(
        ([value, label], i): Action => ({
          id: `${condition}-${value}`,
          label,
          isOn: now === value,
          startsGroup: group > 0 && i === 0,
          run: () => {
            onWords(withValue(words, condition, now === value ? '' : value));
            field.current?.focus();
          },
        }),
      );
    }),
    { id: 'no-conditions', label: 'Without conditions', startsGroup: true, isOff: CONDITIONS.every(({ condition }) => !valueOf(words, condition)), run: () => onWords(CONDITIONS.reduce((text, { condition }) => withValue(text, condition, ''), words)) },
  ];
  return (
    <div className="search pane-search" role="search" onClick={(event) => event.target === event.currentTarget && field.current?.focus()}>
      <SearchIcon size={16} />
      <input ref={field} value={words} placeholder={isBelow ? 'Search here and below' : 'Search in this folder'} aria-label="Search" spellCheck={false} autoComplete="off" onChange={(event) => onWords(event.target.value)} onKeyDown={onKeyDown} />
      {words && (
        <button
          type="button"
          title="Clear the search"
          aria-label="Clear the search"
          onClick={() => {
            onWords('');
            field.current?.focus();
          }}
        >
          <CloseIcon size={14} />
        </button>
      )}
      <MenuButton label="Only some files" icon={<FilterIcon size={15} />} className="" isOn={CONDITIONS.some(({ condition }) => valueOf(words, condition) !== '')} actions={conditions} showMenu={showMenu} />
      <button type="button" className="search-below" aria-pressed={isBelow} title="Also search the folders below" onClick={() => onBelow(!isBelow)}>
        Subfolders
      </button>
    </div>
  );
}
