import type { Entry } from '../entry';
import { canShow, collator, GROUPS, kindOf } from '../kinds';
import type { FolderSize, GroupKey, SortKey, ViewState } from '../types';
import { daysAround } from './days';
import type { Settings } from './settings';

/** Entries below one heading. */
export interface Section {
  key: string;
  /** Empty when there is no heading. */
  label: string;
  entries: Entry[];
}

type Sizes = ReadonlyMap<string, FolderSize>;

/** While a folder is still counted it keeps its place: rows that jump cannot be clicked. */
function sizeOf(entry: Entry, sizes?: Sizes): number | null {
  if (!entry.isFolder) return entry.size;
  const measured = sizes?.get(entry.path);
  return measured?.isDone ? measured.size : null;
}

/** Each of the values and its place when they are sorted as people do it. */
function placesOf(values: string[]): Map<string, number> {
  return new Map([...new Set(values)].sort(collator.compare).map((value, place) => [value, place]));
}

/** One number for each entry, the smallest first. */
function keysFor(entries: Entry[], { sort, isReversed }: ViewState, sizes?: Sizes): Float64Array {
  // The newest and the largest are looked for most.
  const turn = (sort === 'kind') === isReversed ? -1 : 1;
  const keys = new Float64Array(entries.length);
  if (sort === 'kind') {
    const labels = entries.map(({ name, isFolder }) => (isFolder ? 'Folder' : kindOf(name).label));
    const places = placesOf(labels);
    labels.forEach((label, i) => (keys[i] = turn * places.get(label)!));
  } else {
    entries.forEach((entry, i) => {
      const value = sort === 'size' ? sizeOf(entry, sizes) : sort === 'created' ? (entry.created ?? null) : entry.modified;
      // What is not known comes last in both directions.
      keys[i] = value === null ? Infinity : turn * value;
    });
  }
  return keys;
}

/** They come in the order of their names, which stays where the keys are the same. */
function sorted(entries: Entry[], view: ViewState, sizes?: Sizes): Entry[] {
  if (view.sort === 'name') return view.isReversed ? [...entries].reverse() : entries;
  const keys = keysFor(entries, view, sizes);
  // `Infinity - Infinity` is no number, and then the place decides too.
  return Array.from(Uint32Array.from(entries.keys()).sort((a, b) => keys[a] - keys[b] || a - b), (i) => entries[i]);
}

interface Heading {
  key: string;
  label: string;
  /** Where it stands among the others. */
  place: number;
}

const FOLDERS: Heading = { key: 'folders', label: 'Folders', place: -1 };

const SIZES = (
  [
    [1, 'Empty'],
    [16e3, 'Tiny (under 16 KB)'],
    [1e6, 'Small (under 1 MB)'],
    [100e6, 'Medium (under 100 MB)'],
    [1e9, 'Large (under 1 GB)'],
    [Infinity, 'Huge (1 GB and more)'],
  ] as [below: number, label: string][]
).map(([below, label], place) => ({ below, heading: { key: `size-${place}`, label, place } }));

function byKind(): (entry: Entry) => Heading {
  const known = new Map<string, Heading>();
  const groups = GROUPS.map(([group]) => group);
  return ({ name, isFolder }) => {
    if (isFolder) return FOLDERS;
    const { group, label } = kindOf(name);
    let heading = known.get(label);
    if (!heading) {
      const place = groups.indexOf(group);
      heading = { key: `kind-${label}`, label, place: place < 0 ? groups.length : place };
      known.set(label, heading);
    }
    return heading;
  };
}

function byTime(): (entry: Entry) => Heading {
  const { today, yesterday, week, lastWeek, month, lastMonth, year } = daysAround(Date.now());
  const starts: [since: number, label: string][] = [
    [today, 'Today'],
    [yesterday, 'Yesterday'],
    [week, 'Earlier this week'],
    [lastWeek, 'Last week'],
    [month, 'Earlier this month'],
    [lastMonth, 'Last month'],
    [year, 'Earlier this year'],
    [-Infinity, 'Older'],
  ];
  const headings = starts.map(([since, label], place) => ({ since, heading: { key: `time-${place}`, label, place } }));
  return ({ modified }) => headings.find(({ since }) => modified >= since)!.heading;
}

function byLetter(): (entry: Entry) => Heading {
  const known = new Map<string, Heading>();
  return ({ name }) => {
    const first = String.fromCodePoint(name.codePointAt(0) ?? 0);
    let heading = known.get(first);
    if (!heading) {
      // `Ä` is found below A.
      const letter = first.normalize('NFD').toUpperCase().charAt(0);
      if (/\p{N}/u.test(first)) heading = { key: 'name-0', label: '0–9', place: 1 };
      else if (!/\p{L}/u.test(first)) heading = { key: 'name-#', label: '#', place: 0 };
      else {
        const label = first.length > 1 ? first : letter;
        heading = { key: `name-${label}`, label, place: 2 };
      }
      known.set(first, heading);
    }
    return heading;
  };
}

const bySize =
  (sizes?: Sizes) =>
  (entry: Entry): Heading => {
    const size = sizeOf(entry, sizes);
    return size === null ? FOLDERS : SIZES.find(({ below }) => size < below)!.heading;
  };

/** Headings go along with the order of the entries below them. */
function isTurned(group: GroupKey, sort: SortKey, isReversed: boolean): boolean {
  if (group !== sort) return false;
  return group === 'size' ? !isReversed : isReversed;
}

/** What is shown of a folder, in the order and below the headings that the user wants. */
export function arrange(entries: Entry[], view: ViewState, settings: Settings, sizes?: ReadonlyMap<string, FolderSize>): Section[] {
  let shown = settings.showsOthers ? entries : entries.filter(({ isFolder, name }) => isFolder || canShow(name));
  if (settings.foldersFirst) {
    const folders = shown.filter(({ isFolder }) => isFolder);
    const files = shown.filter(({ isFolder }) => !isFolder);
    shown = [...sorted(folders, view, sizes), ...sorted(files, view, sizes)];
  } else shown = sorted(shown, view, sizes);
  const { group } = view;
  if (group === 'none') return [{ key: 'all', label: '', entries: shown }];

  const headingOf = group === 'kind' ? byKind() : group === 'modified' ? byTime() : group === 'size' ? bySize(sizes) : byLetter();
  const sections = new Map<string, { heading: Heading; entries: Entry[] }>();
  for (const entry of shown) {
    const heading = headingOf(entry);
    const section = sections.get(heading.key);
    if (section) section.entries.push(entry);
    else sections.set(heading.key, { heading, entries: [entry] });
  }
  const turn = isTurned(group, view.sort, view.isReversed) ? -1 : 1;
  return [...sections.values()]
    .sort(({ heading: a }, { heading: b }) => Number(b === FOLDERS) - Number(a === FOLDERS) || turn * (a.place - b.place || collator.compare(a.label, b.label)))
    .map(({ heading: { key, label }, entries: own }) => ({ key, label, entries: own }));
}
