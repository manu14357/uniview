import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { urlOf, type Entry } from './api';
import { iconOf } from './icon/kind';
import { SystemIcon } from './icon/SystemIcon';
import { FolderIcon } from './icons';
import { extensionOf, kindOf, logoOf } from './kinds';
import { isRemote } from './remote/address';
import { hasThumbnail, thumbnailOf, type Picture } from './thumbnails';

/** Larger pictures take the page long, and are shown by their kind. */
const LARGEST_PICTURE = 30e6;
/** Those that every browser shows itself. */
const SHOWN = /^(png|apng|jpe?g|jpe|jfif|gif|webp|avif|bmp|ico|svg)$/;

interface BadgeProps {
  name: string;
  isFolder: boolean;
  size?: 'small' | 'large';
  /** The file itself, if there is one: programs and shortcuts have icons of their own. */
  of?: Pick<Entry, 'path' | 'modified'>;
}

/** The kind of a file: the logo of its program, its ending, or the icon that the system has for it. */
export function Badge({ of, ...props }: BadgeProps) {
  const icon = iconOf(props);
  if (!icon) return <Sign {...props} />;
  return (
    <SystemIcon name={props.name} of={icon === 'own' ? of : undefined} size={props.size ?? 'small'}>
      <Sign {...props} />
    </SystemIcon>
  );
}

function Sign({ name, isFolder, size = 'small' }: Omit<BadgeProps, 'of'>) {
  if (isFolder) {
    return (
      <span className={`badge badge-${size} badge-folder`}>
        <FolderIcon size={size === 'large' ? 44 : 18} />
      </span>
    );
  }
  const { group, logo } = kindOf(name);
  const found = logo && logoOf(logo);
  return (
    <span className={`badge badge-${size}`} data-group={group}>
      {found ? (
        <span className="badge-logo" role="img" aria-label={found.name} style={{ '--logo': `url("${found.url}")`, '--brand': found.color } as CSSProperties} />
      ) : (
        <span className="badge-text">{extensionOf(name).slice(0, 5) || 'file'}</span>
      )}
      {found && size === 'large' && <span className="badge-text">{extensionOf(name)}</span>}
    </span>
  );
}

export function Drawn({ picture }: { picture: Picture }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    ref.current?.getContext('2d')?.drawImage(picture.image, 0, 0);
  }, [picture]);
  return <canvas ref={ref} width={picture.image.width} height={picture.image.height} />;
}

/** A file as a picture, if it has one. Made once it is on the screen. */
export function Tile({ entry, theme }: { entry: Entry; theme: 'light' | 'dark' }) {
  const [picture, setPicture] = useState<Picture | null>();
  const [isBroken, setIsBroken] = useState(false);
  const isModel = hasThumbnail(entry);
  const { path, modified } = entry;
  useEffect(() => {
    setPicture(undefined);
    setIsBroken(false);
    if (!isModel) return;
    const controller = new AbortController();
    // Not for what only passes by.
    const timer = setTimeout(() => {
      thumbnailOf(entry, theme, controller.signal).then(
        (found) => controller.signal.aborted || setPicture(found),
        () => controller.signal.aborted || setPicture(null),
      );
    }, 80);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
    // The theme only matters for those that are drawn, which keep the one they have.
  }, [path, modified, isModel]); // eslint-disable-line react-hooks/exhaustive-deps

  if (picture) {
    return (
      <span className="tile" style={{ background: picture.background }}>
        <Drawn picture={picture} />
      </span>
    );
  }
  if (!entry.isFolder && !isBroken && !isRemote(path) && SHOWN.test(extensionOf(entry.name)) && entry.size < LARGEST_PICTURE) {
    return (
      <span className="tile tile-picture">
        <img src={urlOf(entry)} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setIsBroken(true)} />
      </span>
    );
  }
  return (
    <span className={`tile tile-kind${isModel && picture === undefined ? ' tile-waiting' : ''}`}>
      <Badge name={entry.name} isFolder={entry.isFolder} size="large" of={entry} />
    </span>
  );
}
