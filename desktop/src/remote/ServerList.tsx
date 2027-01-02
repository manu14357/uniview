import type { ReactNode } from 'react';
import { openers } from '../around/places';
import type { Action, Point } from '../types';
import { isRemote, rootOf } from './address';
import type { KnownServer } from './api';
import { ServerIcon } from './icons';
import './remote.css';

interface ServerListProps {
  servers: readonly KnownServer[];
  /** The folder that is open. */
  path: string | null;
  dropTarget: string | null;
  onGo: (path: string, where?: 'tab') => void;
  onMenu: (at: Point, server: KnownServer) => void;
  onAdd: () => void;
}

/** The servers in the sidebar. Files dropped on one go into its first folder. */
export function ServerList({
  servers,
  path,
  dropTarget,
  onGo,
  onMenu,
  onAdd,
}: ServerListProps): ReactNode {
  const here = path !== null && isRemote(path) ? rootOf(path).toLowerCase() : null;
  if (!servers.length) {
    return (
      <button type="button" className="place remote-none" onClick={onAdd}>
        <ServerIcon />
        <span>Add an FTP server…</span>
      </button>
    );
  }
  return (
    <ul>
      {servers.map((server) => (
        <li key={server.address}>
          <button
            type="button"
            className="place"
            title={server.address}
            aria-current={here === server.address.toLowerCase() ? 'page' : undefined}
            data-drop={server.path}
            data-dropping={dropTarget === server.path || undefined}
            {...openers(server.path, onGo)}
            onContextMenu={(event) => {
              event.preventDefault();
              onMenu({ x: event.clientX, y: event.clientY }, server);
            }}
          >
            <ServerIcon />
            <span>{server.name}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

interface MenuGiven {
  onGo: (path: string, where?: 'tab') => void;
  onChange: () => void;
  onRemove: () => void;
  onCopyText: (text: string) => void;
}

export const serverMenu = (
  server: KnownServer,
  { onGo, onChange, onRemove, onCopyText }: MenuGiven,
): Action[] => [
  { id: 'open', label: 'Open', run: () => onGo(server.path) },
  { id: 'open-tab', label: 'Open in a new tab', run: () => onGo(server.path, 'tab') },
  {
    id: 'copy-path',
    label: 'Copy the address',
    startsGroup: true,
    run: () => onCopyText(server.path),
  },
  { id: 'server-change', label: 'Change…', startsGroup: true, run: onChange },
  { id: 'server-remove', label: 'Remove from this list…', isDanger: true, run: onRemove },
];
