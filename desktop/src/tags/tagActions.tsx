import type { Action } from '../types';
import { Dot } from './TagDots';
import type { Tags } from './useTags';

/** For the menu of files: one row with the seven tags behind it. A tag is on when all of the files have it. `onNames` shows where they get other names. */
export function TagMenuActions({ tags, of }: Pick<Tags, 'tags' | 'of'>, paths: readonly string[], set: Tags['set'], onNames?: () => void): Action[] {
  const own = paths.map(of);
  const used = tags.filter(({ id }) => own.some((ids) => ids.includes(id)));
  const more: Action[] = tags.map(({ id, name, color }) => {
    const isOn = own.length > 0 && own.every((ids) => ids.includes(id));
    return { id: `tag-${id}`, label: name, icon: <Dot color={color} />, isOn, run: () => set(paths, id, !isOn) };
  });
  more.push({ id: 'tag-none', label: 'No tags', startsGroup: true, isOff: !used.length, run: () => used.forEach(({ id }) => set(paths, id, false)) });
  if (onNames) more.push({ id: 'tag-names', label: 'Tagged files and names…', run: onNames });
  return [{ id: 'tags', label: 'Tags', icon: <Dot color={used[0]?.color ?? 'var(--border-strong)'} />, isOff: !paths.length, more, run: () => undefined }];
}
