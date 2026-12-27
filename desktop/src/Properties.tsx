import { useEffect, useMemo, useState } from 'react';
import type { DocumentInfo } from '../../src';
import { api, type Entry, type PropertyGroup } from './api';
import { formatSize, kindOf } from './kinds';

const moment = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });

const text = (name: string, value: string | number | undefined) => (value ? [{ name, value: { text: typeof value === 'number' ? value.toLocaleString() : value } }] : []);

/** What the viewer knows of a document once it is open, and the file itself does not say. */
function fromViewer({ title, author, version, pageCount, layers, format }: DocumentInfo, known: PropertyGroup[]): PropertyGroup {
  const says = (value?: string) => known.some(({ items }) => items.some((item) => 'text' in item.value && item.value.text === value));
  const isSheets = /^(xls|ods|slddrw|idw)/.test(format);
  return {
    title: 'Content',
    items: [
      ...(says(title) ? [] : text('Title', title)),
      ...(says(author) ? [] : text('Author', author)),
      ...text('Version', version),
      ...(pageCount > 1 ? text(isSheets ? 'Sheets' : layers ? 'Layouts' : /^pp/.test(format) ? 'Slides' : 'Pages', pageCount) : []),
      ...(layers && layers.length > 1 ? text('Layers', layers.length) : []),
    ],
  };
}

interface PropertiesProps {
  entry: Entry;
  /** From the viewer, if the file is open in it. */
  info?: DocumentInfo | null;
  onCopy: (text: string) => void;
}

/** All that a file says of itself. A click copies a value. */
export function Properties({ entry, info, onCopy }: PropertiesProps) {
  const [groups, setGroups] = useState<PropertyGroup[] | null>(null);
  const [words, setWords] = useState('');
  const { path, modified, isFolder } = entry;
  useEffect(() => {
    setGroups(null);
    if (isFolder) return;
    let isCurrent = true;
    api.properties(path).then(
      (found) => isCurrent && setGroups(found),
      () => isCurrent && setGroups([]),
    );
    return () => {
      isCurrent = false;
    };
  }, [path, modified, isFolder]);

  const all = useMemo(() => {
    const file: PropertyGroup = { title: 'File', items: [...text('Name', entry.name), ...text('Kind', kindOf(entry.name).label), ...text('Size', formatSize(entry.size))] };
    const own = groups ?? [];
    file.items.push(...own.filter(({ title }) => title === 'File').flatMap(({ items }) => items), ...text('Path', entry.path));
    const rest = own.filter(({ title }) => title !== 'File');
    const wanted = words.trim().toLowerCase();
    const fits = ({ name, value }: PropertyGroup['items'][number]) => !wanted || `${name} ${'text' in value ? value.text : ''}`.toLowerCase().includes(wanted);
    return [...(info ? [fromViewer(info, rest)] : []), ...rest, file].map(({ title, items }) => ({ title, items: items.filter(fits) })).filter(({ items }) => items.length);
  }, [entry, groups, info, words]);
  const count = (groups ?? []).reduce((sum, { items }) => sum + items.length, 0);

  return (
    <div className="properties">
      {count > 14 && <input className="properties-search" value={words} placeholder="Find a property" aria-label="Find a property" spellCheck={false} onChange={(e) => setWords(e.target.value)} />}
      {all.map(({ title, items }) => (
        <section key={title}>
          <h3>{title}</h3>
          <dl>
            {items.map(({ name, value }, i) => {
              const shown = 'text' in value ? value.text : moment.format(value.time);
              return (
                <div key={`${name}-${i}`} title="Click to copy" onClick={() => !getSelection()?.toString() && onCopy(shown)}>
                  <dt>{name}</dt>
                  <dd>{shown}</dd>
                </div>
              );
            })}
          </dl>
        </section>
      ))}
      {groups === null && !isFolder && <span className="spinner" aria-label="Reading the properties" />}
    </div>
  );
}
