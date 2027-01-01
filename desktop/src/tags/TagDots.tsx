import { useContext } from 'react';
import { TagsContext } from './useTags';
import './tags.css';

export const Dot = ({ color }: { color: string }) => <span className="tags-dot" style={{ background: color }} aria-hidden="true" />;

/** The tags of a file, behind its name. */
export function TagDots({ path }: { path: string }) {
  const { tags, of } = useContext(TagsContext);
  const ids = of(path);
  if (!ids.length) return null;
  const own = tags.filter(({ id }) => ids.includes(id));
  const label = own.map(({ name }) => name).join(', ');
  return (
    <span className="tags-dots" role="img" aria-label={`Tags: ${label}`} title={label}>
      {own.map(({ id, color }) => (
        <Dot key={id} color={color} />
      ))}
    </span>
  );
}
