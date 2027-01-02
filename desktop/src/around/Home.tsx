import type { MouseEvent, ReactNode } from 'react';
import { dragOut } from '../drag';
import type { Entry } from '../entry';
import { ClockIcon, FolderIcon, LogoIcon, OpenIcon, PinIcon } from '../icons';
import { plainName } from '../icon/kind';
import { kindOf } from '../kinds';
import type { HomeProps } from '../props';
import { isRemote } from '../remote/address';
import { formatSize } from '../state/formats';
import { Badge, Tile } from '../Tile';
import type { DriveKind } from '../types';
import { PlaceIcon, RoomBar, roomText } from './PlaceIcon';
import { folderEntry, isOnNetwork, nameOf, openers } from './places';
import './around.css';

const MOST_RECENT = 12;
const DRIVE_WORDS: Record<DriveKind, string> = { disk: 'Drive', removable: 'Removable drive', network: 'Network drive', phone: 'Phone or camera' };

/** The first page: where files are, and those that were open of late. */
export function Home({ places, drives, pinned, recent, theme, settings, onGo, onOpen, onOpenFiles, onOpenFolder, onForgetRecent, onMenu, onProblem, dropTarget, groups }: HomeProps) {
  const own = places.filter(({ kind }) => !/^(disk|removable|network)$/.test(kind));
  const menuFor = (entry: Entry) => ({
    onContextMenu: (event: MouseEvent) => {
      event.preventDefault();
      event.stopPropagation();
      onMenu({ x: event.clientX, y: event.clientY }, entry);
    },
  });
  const folder = (path: string, name: string, icon: ReactNode) => (
    <button key={path} type="button" className="home-folder" title={path} data-drop={path} data-dropping={dropTarget === path || undefined} {...openers(path, onGo)} {...menuFor(folderEntry(path, name))}>
      {icon}
      <span>{name}</span>
    </button>
  );
  const hasPicture = ({ path }: Entry) => !isRemote(path) && settings.hasThumbnails && (settings.networkThumbnails || !isOnNetwork(path, drives));
  return (
    <div
      className="home"
      onContextMenu={(event) => {
        event.preventDefault();
        onMenu({ x: event.clientX, y: event.clientY }, null);
      }}
    >
      <div className="home-inner">
        <header className="home-head">
          <span className="home-mark">
            <LogoIcon size={24} />
          </span>
          <div>
            <h1>Home</h1>
            <p>See any file, right away. Or drop files and folders anywhere in this window.</p>
          </div>
          <div className="home-actions">
            <button type="button" className="button button-main" onClick={onOpenFiles}>
              <OpenIcon size={16} /> Open files
            </button>
            <button type="button" className="button" onClick={onOpenFolder}>
              <FolderIcon size={16} /> Open a folder
            </button>
          </div>
        </header>

        {drives.length > 0 && (
          <section aria-labelledby="home-drives">
            <h2 id="home-drives">Drives</h2>
            <div className="home-drives">
              {drives.map((drive) => (
                <button key={drive.path} type="button" className="home-drive" title={drive.path} data-drop={drive.path} data-dropping={dropTarget === drive.path || undefined} {...openers(drive.path, onGo)} {...menuFor(folderEntry(drive.path, drive.name))}>
                  <PlaceIcon kind={drive.kind} size={26} />
                  <span className="home-drive-about">
                    <strong>{drive.name}</strong>
                    <RoomBar drive={drive} />
                    <span>{roomText(drive) || DRIVE_WORDS[drive.kind]}</span>
                  </span>
                </button>
              ))}
            </div>
          </section>
        )}

        {own.length > 0 && (
          <section aria-labelledby="home-places">
            <h2 id="home-places">Places</h2>
            <div className="home-folders">{own.map(({ name, path, kind }) => folder(path, name, <PlaceIcon kind={kind} size={20} />))}</div>
          </section>
        )}

        {pinned.length > 0 && (
          <section aria-labelledby="home-pinned">
            <h2 id="home-pinned">
              <PinIcon size={15} /> Pinned
            </h2>
            <div className="home-folders">{pinned.map((path) => folder(path, nameOf(path), <Badge name="" isFolder />))}</div>
          </section>
        )}

        {groups}

        {recent.length > 0 && (
          <section aria-labelledby="home-recent">
            <div className="home-title">
              <h2 id="home-recent">
                <ClockIcon size={15} /> Recent files
              </h2>
              <button type="button" className="link" title="Forget these files. The files themselves stay." onClick={onForgetRecent}>
                Forget
              </button>
            </div>
            <div className="home-recent">
              {recent.slice(0, MOST_RECENT).map((entry) => (
                <button key={entry.path} type="button" className="card" title={entry.path} onClick={() => onOpen(entry)} draggable onDragStart={(event) => dragOut(event, entry.name, [entry.path], onProblem)} {...menuFor(entry)}>
                  {hasPicture(entry) ? (
                    <Tile entry={entry} theme={theme} />
                  ) : (
                    <span className="tile tile-kind">
                      <Badge name={entry.name} isFolder={false} size="large" of={entry} />
                    </span>
                  )}
                  <span className="card-name">{plainName(entry)}</span>
                  <span className="card-about">
                    {kindOf(entry.name).label} · {formatSize(entry.size, settings.sizes)}
                  </span>
                </button>
              ))}
            </div>
          </section>
        )}
      </div>
    </div>
  );
}
