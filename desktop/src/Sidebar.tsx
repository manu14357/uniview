import type { ReactNode } from 'react';
import type { Entry, Place, PlaceKind } from './api';
import { Badge } from './Tile';
import { CloseIcon, DesktopIcon, DiskIcon, DocumentsIcon, DownloadsIcon, FolderIcon, HomeIcon, NetworkIcon, OpenIcon, PicturesIcon, PinIcon, SettingsIcon } from './icons';

const ICONS: Record<PlaceKind, (props: { size?: number }) => ReactNode> = {
  home: HomeIcon,
  desktop: DesktopIcon,
  documents: DocumentsIcon,
  downloads: DownloadsIcon,
  pictures: PicturesIcon,
  disk: DiskIcon,
  removable: DiskIcon,
  network: NetworkIcon,
};

interface SidebarProps {
  places: Place[];
  pinned: string[];
  recent: Entry[];
  /** The folder on the screen, or `null` for the first page. */
  path: string | null;
  isBrowsing: boolean;
  onStart: () => void;
  onGo: (path: string) => void;
  onUnpin: (path: string) => void;
  onOpenFile: () => void;
  onRecent: (entry: Entry) => void;
  onSettings: () => void;
}

export function Sidebar({ places, pinned, recent, path, isBrowsing, onStart, onGo, onUnpin, onOpenFile, onRecent, onSettings }: SidebarProps) {
  const item = (key: string, name: string, icon: ReactNode, to: string) => (
    <li key={key}>
      <button type="button" className="place" aria-current={(isBrowsing && path === to) || undefined} title={to} onClick={() => onGo(to)}>
        {icon}
        <span>{name}</span>
      </button>
    </li>
  );
  const own = places.filter(({ kind }) => !/disk|removable|network/.test(kind));
  const disks = places.filter(({ kind }) => /disk|removable|network/.test(kind));
  const iconOf = (kind: PlaceKind) => {
    const Icon = ICONS[kind];
    return <Icon />;
  };
  return (
    <nav className="sidebar" aria-label="Places">
      <button type="button" className="button button-main sidebar-open" title="Open files (Ctrl+O)" onClick={onOpenFile}>
        <OpenIcon size={16} /> Open files
      </button>
      <div className="sidebar-scroll">
        <ul>
          <li>
            <button type="button" className="place" aria-current={(isBrowsing && path === null) || undefined} onClick={onStart}>
              <HomeIcon />
              <span>Start</span>
            </button>
          </li>
        </ul>
        {pinned.length > 0 && (
          <>
            <h2>Pinned</h2>
            <ul>
              {pinned.map((folder) => (
                <li key={folder} className="place-pinned">
                  <button type="button" className="place" aria-current={(isBrowsing && path === folder) || undefined} title={folder} onClick={() => onGo(folder)}>
                    <PinIcon />
                    <span>{folder.split(/[\\/]/).filter(Boolean).pop()}</span>
                  </button>
                  <button type="button" className="place-remove" title="Unpin" aria-label={`Unpin ${folder}`} onClick={() => onUnpin(folder)}>
                    <CloseIcon size={13} />
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
        <h2>Folders</h2>
        <ul>{own.map(({ name, path: to, kind }) => item(to, name, kind === 'home' ? <FolderIcon /> : iconOf(kind), to))}</ul>
        <h2>Drives</h2>
        <ul>{disks.map(({ name, path: to, kind }) => item(to, name, iconOf(kind), to))}</ul>
        {recent.length > 0 && (
          <>
            <h2>Recent</h2>
            <ul>
              {recent.slice(0, 6).map((entry) => (
                <li key={entry.path}>
                  <button type="button" className="place place-file" title={entry.path} onClick={() => onRecent(entry)}>
                    <Badge name={entry.name} isFolder={false} />
                    <span>{entry.name}</span>
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
      <button type="button" className="place sidebar-settings" title="Settings (Ctrl+,)" onClick={onSettings}>
        <SettingsIcon />
        <span>Settings</span>
      </button>
    </nav>
  );
}
