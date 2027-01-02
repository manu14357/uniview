import { useEffect, useReducer, useRef, type ReactNode } from 'react';
import type { Entry } from '../entry';
import { extensionOf } from '../kinds';
import { iconApi } from './api';
import { IconCache, pixelsFor } from './cache';
import { isShortcut } from './kind';
import { useSystemIcons } from './shown';
import './icon.css';

/** Not for what only passes by while the files are scrolled. */
const PATIENCE_MS = 80;
/** As large as they are in icon.css. */
const SIDES = { small: 20, large: 96 };

const icons = new IconCache(
  (bytes) => URL.createObjectURL(new Blob([bytes], { type: 'image/png' })),
  (url) => URL.revokeObjectURL(url),
);

interface SystemIconProps {
  name: string;
  /** The file, if it has an icon of its own; otherwise that of its kind is shown. */
  of?: Pick<Entry, 'path' | 'modified'>;
  size: 'small' | 'large';
  /** Stands there until the icon has come, and when there is none. */
  children: ReactNode;
}

/** The icon that the system has for a file. */
export function SystemIcon({ name, of, size, children }: SystemIconProps) {
  const isOn = useSystemIcons();
  const [, draw] = useReducer((turn: number) => turn + 1, 0);
  const pixels = pixelsFor(SIDES[size], devicePixelRatio);
  const path = of ? of.path : `file.${extensionOf(name)}`;
  const key = `${pixels}|${of ? `${path}|${of.modified}` : extensionOf(name)}`;
  const known = isOn ? icons.known(key) : null;
  /** It stays while it is on the screen, also when the cache lets go of it. */
  const shown = useRef<{ key: string; url: string } | null>(null);
  if (known) shown.current = { key, url: known };
  const url = isOn && shown.current?.key === key ? shown.current.url : null;

  useEffect(() => {
    if (!isOn || icons.known(key) !== undefined) return;
    const controller = new AbortController();
    const timer = setTimeout(() => void icons.get(key, () => iconApi.icon(path, pixels), controller.signal).then(() => controller.signal.aborted || draw()), PATIENCE_MS);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [isOn, key, path, pixels]);

  if (!url) return <>{children}</>;
  return (
    <span className={`badge badge-${size} icon-badge`} aria-hidden="true">
      <span className="icon-box">
        <img
          src={url}
          alt=""
          draggable={false}
          onError={() => {
            icons.spoil(key);
            shown.current = null;
            draw();
          }}
        />
        {isShortcut({ name, isFolder: false }) && (
          <svg className="icon-arrow" viewBox="0 0 12 12">
            <path d="M3.5 8.5 8 4M4.6 3.8h3.6v3.6" />
          </svg>
        )}
      </span>
    </span>
  );
}
