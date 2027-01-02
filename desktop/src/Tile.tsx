import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { urlOf, type Entry } from './api';
import { iconOf } from './icon/kind';
import { SystemIcon } from './icon/SystemIcon';
import { FolderIcon } from './icons';
import { extensionOf, kindOf, logoOf } from './kinds';
import { canHavePicture, loadPicture, showKept } from './pane/photos';
import { isRemote } from './remote/address';
import { hasThumbnail, thumbnailOf, type Picture } from './thumbnails';

/** Larger pictures take the page long, and are shown by their kind. */
const LARGEST_PICTURE = 30e6;
/** Those that every browser shows itself. */
const SHOWN = /^(png|apng|jpe?g|jpe|jfif|gif|webp|avif|bmp|ico|svg)$/;
/** Photos have far more pixels than a card: of these a small one is made, and kept. */
const PHOTO = /^(png|jpe?g|jpe|jfif|webp|avif|bmp)$/;
/** A smaller file is shown as quickly as it is. */
const SMALL_PHOTO = 100_000;
/** What only passes by is not read. */
const PASSING_MS = 80;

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

/** A photo, only as large as it is shown. */
function Photo({ entry, onBroken }: { entry: Entry; onBroken: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { path, modified, isOnline } = entry;
  // Before it is drawn: one that is still there is never missing for a moment.
  useLayoutEffect(() => {
    const element = canvas.current!;
    const pixels = Math.round(Math.max(element.clientHeight, 1) * Math.min(window.devicePixelRatio || 1, 2));
    const draw = (image: ImageBitmap) => {
      element.width = image.width;
      element.height = image.height;
      element.getContext('2d')?.drawImage(image, 0, 0);
    };
    if (showKept(entry, pixels, draw)) return;
    const controller = new AbortController();
    const { signal } = controller;
    const timer = setTimeout(() => loadPicture(entry, pixels, draw, signal).catch(() => signal.aborted || onBroken()), PASSING_MS);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [path, modified, isOnline]); // eslint-disable-line react-hooks/exhaustive-deps -- the rest of an entry changes nothing here
  return (
    <span className="tile tile-picture">
      <canvas ref={canvas} />
    </span>
  );
}

/** A file as a picture, if it has one. Made once it is on the screen. */
export function Tile({ entry, theme }: { entry: Entry; theme: 'light' | 'dark' }) {
  const [picture, setPicture] = useState<Picture | null>();
  const [isBroken, setIsBroken] = useState(false);
  const isModel = hasThumbnail(entry);
  const { path, modified, isOnline } = entry;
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
    }, PASSING_MS);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
    // The theme only matters for those that are drawn, which keep the one they have.
  }, [path, modified, isModel, isOnline]); // eslint-disable-line react-hooks/exhaustive-deps

  if (picture) {
    return (
      <span className="tile" style={{ background: picture.background }}>
        <Drawn picture={picture} />
      </span>
    );
  }
  const ending = entry.isFolder || isBroken || isRemote(path) ? '' : extensionOf(entry.name);
  if (PHOTO.test(ending) && entry.size >= SMALL_PHOTO && canHavePicture(entry)) return <Photo key={`${path}|${modified}`} entry={entry} onBroken={() => setIsBroken(true)} />;
  if (SHOWN.test(ending) && !isOnline && entry.size < LARGEST_PICTURE) {
    return (
      <span className="tile tile-picture">
        <img src={urlOf(entry, true)} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setIsBroken(true)} />
      </span>
    );
  }
  return (
    <span className={`tile tile-kind${isModel && picture === undefined ? ' tile-waiting' : ''}`}>
      <Badge name={entry.name} isFolder={entry.isFolder} size="large" of={entry} />
    </span>
  );
}
