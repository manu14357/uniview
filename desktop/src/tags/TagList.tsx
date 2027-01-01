import { useMemo } from 'react';
import { Dot } from './TagDots';
import type { Tags } from './useTags';
import './tags.css';

/** The tags that are used, for the sidebar. Nothing when there are none. */
export function TagList({ tags, onShow }: { tags: Tags; onShow: (id: string) => void }) {
  const used = useMemo(() => tags.tags.map((tag) => ({ ...tag, count: tags.all(tag.id).length })).filter(({ count }) => count > 0), [tags]);
  if (!used.length) return null;
  return (
    <ul className="tags-list">
      {used.map(({ id, name, color, count }) => (
        <li key={id}>
          <button type="button" className="place" title={`Show all files with the tag “${name}”`} onClick={() => onShow(id)}>
            <Dot color={color} />
            <span className="tags-name">{name}</span>
            <span className="tags-count">{count.toLocaleString('en-US')}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
