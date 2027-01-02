// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nameOf } from '../../desktop/src/around/places';
import {
  childToward,
  isSamePlace as isSameStep,
  stepsOf,
  typedPieces,
} from '../../desktop/src/pane/crumbs';
import { folderOf, isSamePlace } from '../../desktop/src/paths';
import {
  encodePiece,
  folderAbove,
  isRemote,
  lastName,
  nameRoots,
  parentOf,
  readAddress,
  rootOf,
  stepsTo,
} from '../../desktop/src/remote/address';
import type { KnownServer, Tested } from '../../desktop/src/remote/api';
import {
  draftOf,
  draftOfServer,
  inLines,
  problemOf,
  serverOf,
  withAddress,
} from '../../desktop/src/remote/draft';
import { dragFar, onFarDrag, type DragTold } from '../../desktop/src/remote/farDrag';
import { AskServer, ServerDialog } from '../../desktop/src/remote/ServerDialog';
import { useRemote } from '../../desktop/src/remote/useRemote';
import { unpack } from '../../desktop/src/state/listing';
import { hasThumbnail } from '../../desktop/src/thumbnails';

const app = vi.hoisted(() => ({
  servers: vi.fn(),
  save: vi.fn(),
  remove: vi.fn(),
  test: vi.fn(),
  answer: vi.fn(),
  phones: vi.fn(),
}));
const heard = vi.hoisted(() => new Map<string, (payload: unknown) => void>());
vi.mock('../../desktop/src/remote/api', () => ({ remoteApi: app }));
vi.mock('../../desktop/src/api', () => ({ api: {}, urlOf: () => '', partsOf: () => null }));
vi.mock('../../desktop/src/state/useHeard', () => ({
  useHeard: (name: string, tell: (payload: unknown) => void) => void heard.set(name, tell),
}));

const server: KnownServer = {
  name: 'Work',
  host: 'ftp.example.com',
  port: 21,
  user: 'max',
  isEncrypted: true,
  fingerprint: null,
  start: '/home/max',
  asks: false,
  address: 'ftp://max@ftp.example.com',
  path: 'ftp://max@ftp.example.com/home/max',
};
const PHONE = 'phone://%5C%5C%3F%5Cusb%23vid_04e8';

beforeEach(() => {
  // jsdom knows no dialogs.
  HTMLDialogElement.prototype.showModal = function show() {
    this.setAttribute('open', '');
  };
  HTMLDialogElement.prototype.close = function close() {
    this.removeAttribute('open');
  };
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  app.servers.mockResolvedValue([server]);
  app.phones.mockResolvedValue([]);
});
afterEach(() => {
  cleanup();
  nameRoots([]);
  heard.clear();
  vi.resetAllMocks();
});

describe('paths of servers and phones', () => {
  it('are told from those of drives', () => {
    for (const yes of ['ftp://a', 'FTP://a/b', 'ftps://a', 'sftp://a', PHONE])
      expect(isRemote(yes), yes).toBe(true);
    for (const no of ['C:\\ftp', '/ftp://a', '\\\\ftp\\a', 'ftp', 'ftp:a', 'http://a', ''])
      expect(isRemote(no), no).toBe(false);
  });

  it('have names as Rust writes them', () => {
    expect(encodePiece('Gärten & 100%/a\\b?c#"d" +')).toBe(
      'Gärten & 100%25%2Fa%5Cb%3Fc%23%22d%22 +',
    );
    expect(encodePiece('a\u0001b\u0085')).toBe('a%01b%C2%85');
    expect(lastName('ftp://h/Gärten/100%25 a%23')).toBe('100% a#');
    expect(lastName('ftp://h/100%')).toBe('100%');
  });

  it('have folders above them, up to the server', () => {
    const path = 'ftp://max@h:2121/a/b%25';
    expect([rootOf(path), folderAbove(path), parentOf('ftp://h/a'), parentOf('ftp://h')]).toEqual([
      'ftp://max@h:2121',
      'ftp://max@h:2121/a',
      'ftp://h',
      null,
    ]);
    expect(folderOf({ path, name: 'b%', isFolder: false, size: 0, modified: 0 })).toBe(
      'ftp://max@h:2121/a',
    );
    expect(stepsOf(path, '\\')).toEqual([
      { name: 'h:2121', path: 'ftp://max@h:2121' },
      { name: 'a', path: 'ftp://max@h:2121/a' },
      { name: 'b%', path },
    ]);
    expect(childToward('ftp://h/a', 'ftp://h/a/b/c', '\\')).toBe('ftp://h/a/b');
    expect([isSamePlace('ftp://h/a', 'ftp://h/a/'), isSameStep('ftp://h/a', 'ftp://h/b')]).toEqual([
      true,
      false,
    ]);
    // No server is asked while an address is typed.
    expect(typedPieces('ftp://h/a/b', '\\')).toBeNull();
  });

  it('show servers and phones by their names', () => {
    expect([nameOf(PHONE), nameOf('ftp://max@h')]).toEqual(['Phone', 'h']);
    nameRoots([
      { address: PHONE, name: 'Pixel' },
      { address: 'ftp://max@h', name: 'Work' },
    ]);
    expect([nameOf(PHONE), nameOf('ftp://max@h'), nameOf('C:\\a\\b')]).toEqual([
      'Pixel',
      'Work',
      'b',
    ]);
    expect(stepsTo(`${PHONE}/Internal storage/DCIM`).map(({ name }) => name)).toEqual([
      'Pixel',
      'Internal storage',
      'DCIM',
    ]);
  });

  it('come from Rust with plain names and go back encoded', () => {
    const text = new TextEncoder();
    const [path, names] = [text.encode('ftp://h/x'), text.encode('100% ä.txt\0sub/b#.txt\0')];
    const bytes = new ArrayBuffer(16 + 50 + 4 + path.length + names.length);
    const view = new DataView(bytes);
    view.setUint32(0, 2, true);
    view.setUint32(66, path.length, true);
    new Uint8Array(bytes).set(path, 70);
    new Uint8Array(bytes).set(names, 70 + path.length);
    const { parent, entries } = unpack(bytes, 0);
    expect(parent).toBe('ftp://h');
    expect(entries.map(({ name, path: own }) => [name, own])).toEqual([
      ['100% ä.txt', 'ftp://h/x/100%25 ä.txt'],
      ['b#.txt', 'ftp://h/x/sub/b%23.txt'],
    ]);
  });

  it('never get a picture by themselves', () => {
    const entry = { name: 'a.stp', isFolder: false, size: 1, modified: 1 };
    expect([
      hasThumbnail({ ...entry, path: 'C:\\a.stp' }),
      hasThumbnail({ ...entry, path: 'ftp://h/a.stp' }),
    ]).toEqual([true, false]);
  });
});

describe('the fields for a server', () => {
  it('take a whole address apart', () => {
    expect(readAddress(' ftp://max%40a.de:p%3Aw@FTP.Example.com:2121/a b/c%20d/ ')).toEqual({
      host: 'ftp.example.com',
      port: 2121,
      user: 'max@a.de',
      password: 'p:w',
      folder: '/a b/c d',
    });
    expect(readAddress('ftp://[::1]/')).toEqual({
      host: '::1',
      port: 21,
      user: '',
      password: '',
      folder: '',
    });
    for (const bad of ['ftp.example.com', 'sftp://h', 'ftp://', 'ftp://h:99999/', 'C:\\a'])
      expect(readAddress(bad), bad).toBeNull();
    const draft = withAddress(draftOf(), 'ftp://max:secret@h/x');
    expect(draft).toMatchObject({
      host: 'h',
      user: 'max',
      password: 'secret',
      start: '/x',
      isEncrypted: true,
    });
    expect(withAddress(draft, 'other')).toMatchObject({ host: 'other', user: 'max' });
  });

  it('say what is wrong', () => {
    const good = { ...draftOf(), host: '192.168.1.20' };
    expect(problemOf(good)).toBe('');
    expect(problemOf({ ...good, host: 'sftp://h' })).toContain('SFTP');
    for (const bad of [
      { host: ' ' },
      { host: 'a b' },
      { host: 'http://h' },
      { port: '0' },
      { port: '21a' },
      { port: '70000' },
      { isEncrypted: false },
    ])
      expect(problemOf({ ...good, ...bad }), JSON.stringify(bad)).not.toBe('');
    expect(problemOf({ ...good, isEncrypted: false, isAware: true })).toBe('');
  });

  it('keep what is known of a server, but not its password', () => {
    const draft = draftOfServer(server);
    expect(draft.password).toBeNull();
    const { address: _address, path: _path, ...own } = server;
    expect(serverOf(draft)).toEqual(own);
    expect(JSON.stringify(serverOf({ ...draft, password: 'secret' }))).not.toContain('secret');
    expect(inLines(Array(32).fill('AB').join(':')).map((line) => line.length)).toEqual([47, 47]);
  });
});

describe('the dialog for a server', () => {
  const type = (label: string, value: string) =>
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  const press = (name: string) =>
    act(async () => void fireEvent.click(screen.getByRole('button', { name })));
  const open = (one: KnownServer | null = null, typed = '') => {
    const onDone = vi.fn();
    render(createElement(ServerDialog, { server: one, typed, isMac: false, onDone }));
    return onDone;
  };

  it('connects first and then saves', async () => {
    app.test.mockResolvedValue({ kind: 'good', start: '/home/max' } satisfies Tested);
    app.save.mockResolvedValue({ server, note: null });
    const onDone = open();
    type('Address', 'ftp://max:secret@ftp.example.com');
    await press('Connect and save');
    const [saved, password, old] = app.save.mock.calls[0];
    expect(saved).toMatchObject({
      host: 'ftp.example.com',
      port: 21,
      user: 'max',
      isEncrypted: true,
      start: '/home/max',
    });
    expect([password, old]).toEqual(['secret', null]);
    expect(onDone).toHaveBeenCalledWith(server, null);
  });

  it('asks nothing of a server while the fields are wrong', async () => {
    open();
    await press('Test the connection');
    expect(app.test).not.toHaveBeenCalled();
    expect(screen.getByText(/Type the address/)).toBeTruthy();
  });

  it('shows the fingerprint of an unknown certificate and tries again when it is good', async () => {
    const fingerprint = Array(32).fill('AB').join(':');
    app.test
      .mockResolvedValueOnce({
        kind: 'certificate',
        text: 'It has expired.',
        fingerprint,
      } satisfies Tested)
      .mockResolvedValueOnce({ kind: 'good', start: '' } satisfies Tested);
    open(null, 'ftp://h');
    await press('Test the connection');
    expect(screen.getByLabelText('Fingerprint of the certificate').textContent).toContain('AB:AB');
    await press('It is the same, trust it');
    expect(app.test.mock.calls.map(([tested]) => tested.fingerprint)).toEqual([null, fingerprint]);
    expect(screen.getByText('The connection works.')).toBeTruthy();
  });

  it('goes without encryption only after a clear yes', async () => {
    app.test.mockResolvedValue({ kind: 'good', start: '' } satisfies Tested);
    open(null, 'ftp://h');
    type('Encryption', 'no');
    expect(screen.getByText(/can be read on their way/)).toBeTruthy();
    await press('Test the connection');
    expect(app.test).not.toHaveBeenCalled();
    fireEvent.click(screen.getByLabelText(/I know that/));
    await press('Test the connection');
    expect(app.test.mock.calls[0][0].isEncrypted).toBe(false);
  });

  it('leaves the password that is kept as it is', async () => {
    app.test.mockResolvedValue({
      kind: 'password',
      text: 'The server does not let you in.',
    } satisfies Tested);
    open(server);
    await press('Save');
    expect(app.test.mock.calls[0].slice(1)).toEqual([null, server.address]);
    expect(app.save).not.toHaveBeenCalled();
    expect(screen.getByText('The server does not let you in.')).toBeTruthy();
  });

  it('gives the answer to a server that asks', async () => {
    app.answer.mockResolvedValue(null);
    const onDone = vi.fn();
    render(
      createElement(AskServer, {
        asks: { address: server.address, kind: 'password', text: 'why', fingerprint: null },
        server,
        isMac: false,
        onDone,
      }),
    );
    type('Password of max at ftp.example.com', 'secret');
    await press('Connect');
    expect(app.answer).toHaveBeenCalledWith(server.address, { password: 'secret', isKept: true });
    expect(onDone).toHaveBeenCalledWith(true, null);
  });
});

describe('servers in the window', () => {
  let remote: ReturnType<typeof useRemote>;
  const show = async () => {
    const told = { onGo: vi.fn(), onChanged: vi.fn(), onProblem: vi.fn() };
    const Part = () => {
      remote = useRemote({ isMac: false, ...told });
      return createElement('div', null, remote.dialog);
    };
    await act(async () => void render(createElement(Part)));
    return told;
  };
  const asks = () =>
    act(async () =>
      heard.get('remote-asks')!({
        address: server.address,
        kind: 'password',
        text: 'It needs a password.',
        fingerprint: null,
      }),
    );

  it('asks once, and not again when the user does not want to answer', async () => {
    await show();
    await asks();
    expect(screen.getByText('Password for “Work”')).toBeTruthy();
    await act(async () => void fireEvent.click(screen.getByText('Cancel')));
    await asks();
    expect(screen.queryByText('Password for “Work”')).toBeNull();
    // Opened once more, it asks again.
    act(() => remote.again());
    await asks();
    expect(screen.getByText('Password for “Work”')).toBeTruthy();
  });

  it('wants an unknown server to be added before it is opened', async () => {
    await show();
    let wanted: boolean[] = [];
    act(
      () =>
        void (wanted = ['C:\\a', 'ftp://max@ftp.example.com/x'].map((text) => remote.wants(text))),
    );
    expect(wanted).toEqual([false, false]);
    act(() => void (wanted = [remote.wants('ftp://max:secret@other.de/x')]));
    expect(wanted).toEqual([true]);
    expect((screen.getByLabelText('Address') as HTMLInputElement).value).toBe('other.de');
    expect((screen.getByLabelText('Password') as HTMLInputElement).value).toBe('secret');
  });

  it('shows phones beside the drives', async () => {
    app.phones.mockResolvedValue([{ name: 'Pixel', path: PHONE, total: 100, free: 40 }]);
    await show();
    expect(remote.phones).toEqual([
      { name: 'Pixel', path: PHONE, kind: 'phone', total: 100, free: 40, hasBin: false },
    ]);
    expect(nameOf(PHONE)).toBe('Pixel');
  });
});

describe('a drag of files that are not on a drive', () => {
  it('is told like one of the system, and ends with Escape', () => {
    const told: DragTold[] = [];
    const end = onFarDrag((one) => told.push(one));
    const onEnd = vi.fn();
    const mouse = (kind: string, buttons: number) =>
      window.dispatchEvent(new MouseEvent(kind, { clientX: 5, clientY: 6, buttons }));
    dragFar(['ftp://h/a%25.txt'], onEnd);
    mouse('mousemove', 1);
    expect(document.querySelector('.remote-drag')?.textContent).toBe('a%.txt');
    mouse('mouseup', 0);
    expect(told).toEqual([
      { type: 'over', paths: ['ftp://h/a%25.txt'], at: { x: 5, y: 6 } },
      { type: 'drop', paths: ['ftp://h/a%25.txt'], at: { x: 5, y: 6 } },
    ]);
    expect([document.querySelector('.remote-drag'), onEnd.mock.calls.length]).toEqual([null, 1]);
    dragFar(['ftp://h/a', 'ftp://h/b'], onEnd);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    mouse('mousemove', 1);
    expect(told.slice(2)).toEqual([{ type: 'leave' }]);
    end();
  });
});
