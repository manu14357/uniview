import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Ask } from '../around/dialogs';
import { useHeard } from '../state/useHeard';
import type { Drive } from '../types';
import { isRemote, nameRoots, readAddress, rootOf } from './address';
import { remoteApi, type Asks, type KnownServer, type Phone } from './api';
import { AskServer, ServerDialog } from './ServerDialog';

/** Phones are looked for this often, and only while the window is used. */
const LOOK_MS = 5000;

const isSame = (a: readonly Phone[], b: readonly Phone[]) =>
  a.length === b.length &&
  a.every(
    (phone, i) =>
      phone.path === b[i].path &&
      phone.name === b[i].name &&
      phone.free === b[i].free &&
      phone.total === b[i].total,
  );
const asDrive = ({ name, path, total, free }: Phone): Drive => ({
  name,
  path,
  kind: 'phone',
  total,
  free,
  hasBin: false,
});

type Shown =
  | { kind: 'add'; typed: string }
  | { kind: 'change'; server: KnownServer }
  | { kind: 'remove'; server: KnownServer }
  | { kind: 'asks'; asks: Asks; server: KnownServer };

interface RemoteProps {
  isMac: boolean;
  onGo: (path: string) => void;
  /** Folders are to be read again. */
  onChanged: () => void;
  onProblem: (cause: unknown) => void;
}

/** Servers and phones: which there are, and the dialogs that belong to them. */
export function useRemote({ isMac, onGo, onChanged, onProblem }: RemoteProps) {
  const [servers, setServers] = useState<KnownServer[]>([]);
  const [phones, setPhones] = useState<Phone[]>([]);
  const [shown, setShown] = useState<Shown | null>(null);
  /** The user did not want to answer these. They are not asked again until they are opened once more. */
  const quiet = useRef(new Set<string>());
  // Before anything is drawn that shows a name of them.
  nameRoots([...servers, ...phones.map(({ name, path }) => ({ name, address: path }))]);

  const look = useCallback(() => void remoteApi.servers().then(setServers, onProblem), [onProblem]);
  useEffect(look, [look]);
  useHeard('remote-servers', look);

  useEffect(() => {
    if (isMac) return;
    let isCurrent = true;
    const lookForPhones = () => {
      if (!document.hasFocus()) return;
      remoteApi.phones().then(
        (found) => isCurrent && setPhones((now) => (isSame(now, found) ? now : found)),
        () => undefined, // without them everything else works
      );
    };
    lookForPhones();
    const timer = setInterval(lookForPhones, LOOK_MS);
    window.addEventListener('focus', lookForPhones);
    return () => {
      isCurrent = false;
      clearInterval(timer);
      window.removeEventListener('focus', lookForPhones);
    };
  }, [isMac]);

  useHeard<Asks>('remote-asks', (asks) => {
    // Every window hears it. The one that is used asks.
    if (!document.hasFocus() || shown || quiet.current.has(asks.address)) return;
    const server = servers.find(({ address }) => address === asks.address);
    if (!server) return;
    setShown(asks.kind === 'plain' ? { kind: 'change', server } : { kind: 'asks', asks, server });
  });

  const again = useCallback(() => quiet.current.clear(), []);
  const add = useCallback((typed = '') => setShown({ kind: 'add', typed }), []);
  /** Whether a typed address is one of a server that has to be added first. Then the dialog for that is there. */
  const wants = useCallback(
    (typed: string) => {
      const read = isRemote(typed) ? readAddress(typed) : null;
      if (!read) return false;
      again();
      const isKnown = servers.some(
        ({ host, port, user }) =>
          host === read.host &&
          port === read.port &&
          user === (read.user.toLowerCase() === 'anonymous' ? '' : read.user),
      );
      if (isKnown && !read.password) return false;
      add(typed);
      return true;
    },
    [servers, add, again],
  );

  const drives = useMemo(() => phones.map(asDrive), [phones]);
  const close = () => setShown(null);
  const tellNote = (note?: string | null) => {
    if (note) onProblem(note);
  };
  let dialog: ReactNode = null;
  if (shown?.kind === 'add' || shown?.kind === 'change') {
    dialog = (
      <ServerDialog
        key={shown.kind === 'add' ? 'new' : shown.server.address}
        server={shown.kind === 'add' ? null : shown.server}
        typed={shown.kind === 'add' ? shown.typed : ''}
        isMac={isMac}
        onDone={(saved, note) => {
          close();
          if (!saved) {
            if (shown.kind === 'change') quiet.current.add(shown.server.address);
            return;
          }
          again();
          look();
          tellNote(note);
          if (shown.kind === 'add') onGo(saved.path);
          else onChanged();
        }}
      />
    );
  } else if (shown?.kind === 'asks') {
    const { asks, server } = shown;
    dialog = (
      <AskServer
        asks={asks}
        server={server}
        isMac={isMac}
        onDone={(isAnswered, note) => {
          close();
          if (!isAnswered) return void quiet.current.add(asks.address);
          tellNote(note);
          onChanged();
        }}
      />
    );
  } else if (shown?.kind === 'remove') {
    const { server } = shown;
    dialog = (
      <Ask
        title={`Remove “${server.name}” from this list?`}
        text="UniView forgets its address and its password. The files on the server stay as they are."
        confirm="Remove"
        isDanger
        onDone={(isConfirmed) => {
          close();
          if (isConfirmed) remoteApi.remove(server.address).then(look, onProblem);
        }}
      />
    );
  }

  return {
    servers,
    /** Beside the drives. */
    phones: drives,
    dialog,
    add,
    change: (server: KnownServer) => setShown({ kind: 'change', server }),
    remove: (server: KnownServer) => setShown({ kind: 'remove', server }),
    wants,
    again,
    serverOf: (path: string) =>
      servers.find(({ address }) => address.toLowerCase() === rootOf(path).toLowerCase()),
  };
}
