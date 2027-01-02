import { useMemo, useState, type KeyboardEvent } from 'react';
import { Modal } from '../around/Modal';
import { nameOf } from '../around/places';
import { useLooks } from '../basket/looks';
import { plainName } from '../icon/kind';
import { CloseIcon, RevealIcon } from '../icons';
import { folderOf } from '../paths';
import { formatSize, plural } from '../state/formats';
import { Badge } from '../Tile';
import { useRows } from '../useRows';
import { Dot } from './TagDots';
import type { Tag } from './tags';
import type { Tags } from './useTags';
import './tags.css';

interface TaggedFilesProps {
  tags: Tags;
  /** The tag to begin with. */
  first: string;
  /** Opens a file or goes to a folder. */
  onOpen: (path: string) => void;
  /** Goes to the folder that it is in. */
  onShow: (path: string) => void;
  onClose: () => void;
}

const ROW = 36;

/** Kept when it is left or with Enter. */
function NameField({ tag, onName }: { tag: Tag; onName: (name: string) => void }) {
  const [name, setName] = useState(tag.name);
  const save = () => {
    if (name !== tag.name) onName(name);
    if (!name.trim()) setName(tag.name);
  };
  return (
    <label className="tags-field">
      Name of this tag
      <input
        type="text"
        value={name}
        maxLength={30}
        spellCheck={false}
        onChange={(event) => setName(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.key !== 'Enter') return;
          event.preventDefault();
          save();
        }}
      />
    </label>
  );
}

function Files({ tags, tag, paths, onOpen, onShow }: { tags: Tags; tag: Tag; paths: readonly string[] } & Pick<TaggedFilesProps, 'onOpen' | 'onShow'>) {
  const rows = useRows(paths.length, { width: 0, height: ROW });
  const { from, to } = rows;
  // Only for those on the screen is the drive asked.
  const looks = useLooks(useMemo(() => paths.slice(from, to), [paths, from, to]));
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    const at = Number((event.target as HTMLElement).closest<HTMLElement>('[data-at]')?.dataset.at ?? NaN) + by;
    if (!by || !(at >= 0 && at < paths.length)) return;
    event.preventDefault();
    rows.show(at);
    event.currentTarget.querySelector<HTMLElement>(`[data-at="${at}"] .tags-open`)?.focus();
  };
  return (
    <div ref={rows.ref} className="tags-files" role="list" aria-label={`Files with the tag ${tag.name}`} onScroll={rows.onScroll} onKeyDown={onKeyDown}>
      <div style={{ height: rows.total }}>
        <div style={{ transform: `translateY(${rows.offset}px)` }}>
          {paths.slice(from, to).map((path, place) => {
            const look = looks.get(path);
            const entry = look?.entry ?? { name: nameOf(path), path, isFolder: false, size: 0, modified: 0 };
            const isGone = look !== undefined && !look.entry;
            return (
              <div key={path} className="tags-row" role="listitem" data-at={from + place} data-gone={isGone || undefined} title={isGone ? look.problem : path} style={{ height: ROW }}>
                <button type="button" className="tags-open" disabled={isGone} onClick={() => onOpen(path)}>
                  <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
                  <span className="tags-name">{plainName(entry)}</span>
                  <span className="tags-place">{folderOf(entry)}</span>
                  <span className="tags-about">{isGone ? 'Not found' : !look ? '' : entry.isFolder ? 'Folder' : formatSize(entry.size)}</span>
                </button>
                <button type="button" className="tool tags-tool" disabled={isGone} title="Show in its folder" aria-label={`Show ${entry.name} in its folder`} onClick={() => onShow(path)}>
                  <RevealIcon size={15} />
                </button>
                <button type="button" className="tool tags-tool" title="Take the tag off. The file stays as it is." aria-label={`Take the tag off ${entry.name}`} onClick={() => tags.set([path], tag.id, false)}>
                  <CloseIcon size={13} />
                </button>
              </div>
            );
          })}
        </div>
      </div>
      {!paths.length && <p className="tags-none">Nothing has this tag. Right-click a file and choose Tags to give it one.</p>}
    </div>
  );
}

/** All files and folders with a tag, wherever they are, and the names of the tags. */
export function TaggedFiles({ tags, first, onOpen, onShow, onClose }: TaggedFilesProps) {
  const [chosen, setChosen] = useState(first);
  const tag = tags.tags.find(({ id }) => id === chosen) ?? tags.tags[0];
  const lists = useMemo(() => new Map(tags.tags.map(({ id }) => [id, tags.all(id)])), [tags]);
  const paths = lists.get(tag.id) ?? [];
  return (
    <Modal className="tags-dialog" label="Tagged files" onCancel={onClose}>
      <div className="modal-inner tags-inner">
        <header className="modal-head">
          <h1>Tagged files</h1>
          <button type="button" className="tool" title="Close" aria-label="Close" onClick={onClose}>
            <CloseIcon />
          </button>
        </header>
        <div className="tags-chips" role="group" aria-label="Tags">
          {tags.tags.map(({ id, name, color }) => (
            <button key={id} type="button" className="chip" data-first={id === tag.id || undefined} aria-pressed={id === tag.id} onClick={() => setChosen(id)}>
              <Dot color={color} /> {name} <span>{(lists.get(id)?.length ?? 0).toLocaleString('en-US')}</span>
            </button>
          ))}
        </div>
        <Files key={`files-${tag.id}`} tags={tags} tag={tag} paths={paths} onOpen={onOpen} onShow={onShow} />
        <footer className="tags-foot">
          <NameField key={tag.id} tag={tag} onName={(name) => tags.rename(tag.id, name)} />
          <span role="status">{tags.isFull ? 'There is no more room for tags. Take some off, or the last ones are lost when UniView is closed.' : plural(paths.length, 'item')}</span>
        </footer>
      </div>
    </Modal>
  );
}
