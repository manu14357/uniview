// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Start } from '../../desktop/src/api';
import type { Entry } from '../../desktop/src/entry';
import type { SystemState } from '../../desktop/src/everywhere/api';
import { ComesForward } from '../../desktop/src/everywhere/ComesForward';
import { Finder } from '../../desktop/src/everywhere/Finder';
import { keepUsed, readUsed, usedFor, withUse, type Used } from '../../desktop/src/everywhere/often';
import { arrangeFound, findPrograms, programName } from '../../desktop/src/everywhere/programs';
import { useSystemLines } from '../../desktop/src/everywhere/useSystemLines';
import type { Found } from '../../desktop/src/find/api';
import type { NearbyState } from '../../desktop/src/nearby/api';
import { DEFAULTS } from '../../desktop/src/state/settings';

const index = vi.hoisted(() => ({ find: vi.fn(), state: vi.fn(), set: vi.fn(), again: vi.fn() }));
const app = vi.hoisted(() => ({ fileEntry: vi.fn(), openElsewhere: vi.fn() }));
const finder = vi.hoisted(() => ({ programs: vi.fn(), show: vi.fn(), hide: vi.fn(), open: vi.fn() }));
const system = vi.hoisted(() => ({ state: vi.fn(), keepRunning: vi.fn(), startWithSystem: vi.fn(), openByKeys: vi.fn(), setFinder: vi.fn(), holdFinder: vi.fn(), comeForward: vi.fn() }));
const nearby = vi.hoisted(() => ({ now: null as NearbyState | null }));
const look = vi.hoisted(() => ({ whenLookedAt: vi.fn() }));
vi.mock('../../desktop/src/everywhere/look', () => look);
vi.mock('../../desktop/src/nearby/useNearby', () => ({ useNearby: () => nearby.now }));
const icon = vi.hoisted(() => ({ icon: vi.fn(), target: vi.fn() }));
const heard = vi.hoisted(() => new Map<string, (payload: unknown) => void>());
vi.mock('../../desktop/src/find/api', () => ({ findApi: index }));
vi.mock('../../desktop/src/api', () => ({ api: app }));
vi.mock('../../desktop/src/everywhere/api', () => ({ finderApi: finder, systemApi: system }));
vi.mock('../../desktop/src/icon/api', () => ({ iconApi: icon }));
vi.mock('../../desktop/src/Tile', () => ({ Badge: () => null }));
vi.mock('../../desktop/src/useSettings', () => ({ useSettings: () => ({ settings: DEFAULTS }) }));
vi.mock('../../desktop/src/state/useHeard', () => ({ useHeard: (name: string, tell: (payload: unknown) => void) => void heard.set(name, tell) }));

const MENU = 'C:\\ProgramData\\Start Menu';
const program = (name: string): Entry => ({ name: `${name}.lnk`, path: `${MENU}\\${name}.lnk`, isFolder: false, size: 1, modified: 1 });
const file = (name: string, isFolder = false): Entry => ({ name, path: `C:\\work\\${name}`, isFolder, size: 1, modified: 1 });
const PROGRAMS = ['Visual Studio Code', 'Calculator', 'Word', 'WordPad', 'Password Safe', 'Event Viewer'].map(program);
const names = (entries: readonly Entry[]) => entries.map(programName);
const answer = (entries: Entry[]): Found => ({ id: 1, entries, found: entries.length, isCut: false, isStopped: false, ms: 1, all: 9, isReady: true, isWalking: false });
const settle = (ms = 0) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  for (const call of [index, app, finder, system, icon].flatMap((one) => Object.values(one))) call.mockReset().mockResolvedValue(undefined);
  index.state.mockResolvedValue({ names: 9, folders: 1, isReady: true, isWalking: false, updated: 1, bytes: 1, isOn: true });
  finder.programs.mockResolvedValue(PROGRAMS);
  app.fileEntry.mockImplementation(async (path: string) => file(path.split('\\').pop()!));
  heard.clear();
  localStorage.clear();
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  // jsdom has no dialogs.
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
  Object.defineProperties(HTMLElement.prototype, { clientHeight: { configurable: true, value: 500 }, clientWidth: { configurable: true, value: 700 } });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  for (const name of ['clientHeight', 'clientWidth']) Reflect.deleteProperty(HTMLElement.prototype, name);
});

describe('programs by their names', () => {
  it('begin with the best', () => {
    expect(names(findPrograms(PROGRAMS, 'word'))).toEqual(['Word', 'WordPad', 'Password Safe']);
    expect(names(findPrograms(PROGRAMS, 'CODE vis'))).toEqual(['Visual Studio Code']);
    expect(names(findPrograms(PROGRAMS, 'vsc'))).toEqual(['Visual Studio Code']);
    expect(findPrograms(PROGRAMS, 'nothing')).toEqual([]);
    expect(findPrograms(PROGRAMS, ' ')).toEqual([]);
  });

  it('are called as people know them', () => expect([programName(program('Word')), programName({ ...file('Notes.app'), isFolder: true }), programName(file('a.stp'))]).toEqual(['Word', 'Notes', 'a.stp']));
});

describe('what was opened often', () => {
  const opened = (used: Used[], entry: Entry, text: string, now = 1) => withUse(used, entry, entry.name.endsWith('.lnk'), text, now);

  it('comes first for the letters it was opened with', () => {
    let used = opened([], PROGRAMS[3], 'Wo');
    used = opened(used, PROGRAMS[2], 'word');
    used = opened(used, PROGRAMS[3], 'wo ');
    expect(usedFor(used, 'wo', 3).map(({ name }) => name)).toEqual(['WordPad.lnk', 'Word.lnk']);
    expect(usedFor(used, 'w', 1).map(({ name }) => name)).toEqual(['WordPad.lnk']);
    // More letters leave only what has them.
    expect(usedFor(used, 'wordp', 3).map(({ name }) => name)).toEqual(['WordPad.lnk']);
    expect(usedFor(used, 'x', 3)).toEqual([]);
    expect(usedFor(used, '', 3)).toHaveLength(2);
  });

  it('is kept, and what is broken is left out', () => {
    keepUsed(opened([], PROGRAMS[0], 'vsc', 7));
    expect(readUsed()).toMatchObject([{ name: 'Visual Studio Code.lnk', isProgram: true, letters: { vsc: 1 }, last: 7 }]);
    localStorage.setItem('finder-used', '[1, null, {"name":"a"}]');
    expect(readUsed()).toEqual([]);
    localStorage.setItem('finder-used', '{');
    expect(readUsed()).toEqual([]);
  });

  it('does not grow without end', () => {
    let used: Used[] = [];
    for (let i = 0; i < 320; i++) used = opened(used, file(`${i}.stp`), 'a');
    for (let i = 0; i < 30; i++) used = opened(used, file('a.stp'), `a${i}`);
    expect(used).toHaveLength(300);
    expect(Object.keys(used[0].letters)).toHaveLength(20);
    expect(used[0].letters).toHaveProperty('a29', 1);
  });

  it('is followed by programs and then by files, each once', () => {
    const plan = file('word plan.dwg');
    const used = opened(opened([], PROGRAMS[4], 'word'), program('Gone word'), 'word');
    const all = arrangeFound('word', [plan, PROGRAMS[2], file('words', true)], PROGRAMS, used);
    expect(names(all)).toEqual(['Password Safe', 'Word', 'WordPad', 'word plan.dwg', 'words']);
    // Only files have a size.
    expect(arrangeFound('word size:>1mb', [plan], PROGRAMS, used)).toEqual([plan]);
    expect(names(arrangeFound('', [], PROGRAMS, used))).toEqual(['Password Safe']);
  });
});

describe('the small window', () => {
  const open = async () => {
    render(createElement(Finder, { start: { isMac: false } as Start }));
    await settle();
    return () => screen.getByRole<HTMLInputElement>('combobox');
  };
  const type = async (field: HTMLInputElement, value: string) => {
    fireEvent.change(field, { target: { value } });
    await settle(50);
  };

  it('starts a program, and has it first the next time', async () => {
    index.find.mockResolvedValue(answer([file('wordy.txt')]));
    const field = await open();
    await type(field(), 'word');
    expect(screen.getAllByRole('option').map((row) => row.querySelector('.find-name')!.textContent)).toEqual(['Word', 'WordPad', 'Password Safe', 'wordy.txt']);
    expect(screen.getAllByText('Program')).toHaveLength(3);
    fireEvent.keyDown(field(), { key: 'ArrowDown' });
    fireEvent.keyDown(field(), { key: 'Enter' });
    await settle();
    expect(app.openElsewhere).toHaveBeenCalledWith(PROGRAMS[3].path);
    expect(finder.hide).toHaveBeenCalledTimes(1);
    await type(field(), 'word');
    expect(screen.getAllByRole('option')[0].textContent).toContain('WordPad');
  });

  it('opens a file in the window with tabs, and its folder with Ctrl', async () => {
    index.find.mockResolvedValue(answer([file('valve.stp'), file('film.xyz')]));
    const field = await open();
    await type(field(), 'zz valve');
    fireEvent.keyDown(field(), { key: 'Enter' });
    await settle();
    expect(finder.open).toHaveBeenLastCalledWith('C:\\work\\valve.stp', false);
    await type(field(), 'zz film');
    fireEvent.click(screen.getByTitle('C:\\work\\film.xyz'), { ctrlKey: true });
    await settle();
    expect(finder.open).toHaveBeenLastCalledWith('C:\\work\\film.xyz', true);
    expect(app.openElsewhere).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTitle('C:\\work\\film.xyz'));
    await settle();
    expect(app.openElsewhere).toHaveBeenCalledWith('C:\\work\\film.xyz');
  });

  it('closes with Escape, and comes back to tell of a problem', async () => {
    index.find.mockResolvedValue(answer([]));
    app.openElsewhere.mockRejectedValue('It is not there any more.');
    const field = await open();
    await type(field(), 'calc');
    fireEvent.keyDown(field(), { key: 'Escape' });
    expect(finder.hide).toHaveBeenCalledTimes(1);
    await settle(50);
    fireEvent.keyDown(field(), { key: 'Enter' });
    await settle();
    expect(finder.show).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('alert').textContent).toBe('It is not there any more.');
  });

  it('looks for programs again each time it is shown', async () => {
    const field = await open();
    field().blur();
    await act(async () => heard.get('finder-shown')!(null));
    expect(finder.programs).toHaveBeenCalledTimes(2);
    expect(document.activeElement).toBe(field());
  });
});

describe('the lines of the settings', () => {
  const STATE: SystemState = { keepsRunning: false, startsWithSystem: false, opensByKeys: false, finds: false, finderKeys: 'Ctrl+Alt+Space', finderProblem: '' };
  const problems = vi.fn();
  function Lines() {
    const lines = useSystemLines(false, problems);
    return createElement(
      'div',
      null,
      Object.entries(lines).map(([id, { text, control, below }]) => createElement('section', { key: id }, text, control, below)),
    );
  }
  const show = async (state: Partial<SystemState>) => {
    system.state.mockResolvedValue({ ...STATE, ...state });
    render(createElement(Lines));
    await settle();
  };
  const line = (name: string) => screen.getByRole<HTMLButtonElement>('switch', { name });
  const isOn = (name: string) => line(name).getAttribute('aria-checked') === 'true';

  beforeEach(() => problems.mockReset());

  it('show what the system does', async () => {
    await show({ keepsRunning: true, opensByKeys: true });
    expect(['Keep running in the background', 'Start with the computer', 'Win+E opens UniView', 'Search from everywhere'].map(isOn)).toEqual([true, false, true, false]);
    system.openByKeys.mockResolvedValue({ ...STATE, keepsRunning: true });
    fireEvent.click(line('Win+E opens UniView'));
    await settle();
    expect(system.openByKeys).toHaveBeenCalledWith(false);
    expect(isOn('Win+E opens UniView')).toBe(false);
  });

  it('start with the computer only when UniView keeps running', async () => {
    await show({});
    expect(line('Start with the computer').disabled).toBe(true);
    system.keepRunning.mockRejectedValue('No room.');
    fireEvent.click(line('Keep running in the background'));
    await settle();
    expect(problems).toHaveBeenCalledWith('No room.');
    expect(isOn('Keep running in the background')).toBe(false);
  });

  it('take other keys for the search, and say when they are taken', async () => {
    await show({ finds: true });
    expect(screen.getByText(/only while UniView is running/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /Keys of the search/ }));
    expect(system.holdFinder).toHaveBeenLastCalledWith(true);
    fireEvent.keyDown(window, { key: 'j', code: 'KeyJ' });
    expect(screen.getByRole('alert').textContent).toMatch(/letter alone/);
    system.setFinder.mockRejectedValue('Another program uses these keys already. Choose others.');
    fireEvent.keyDown(window, { key: 'j', code: 'KeyJ', ctrlKey: true, altKey: true });
    await settle();
    expect(system.setFinder).toHaveBeenCalledWith(true, 'Ctrl+Alt+J');
    expect(system.holdFinder).toHaveBeenLastCalledWith(false);
    expect(screen.getByRole('alert').textContent).toMatch(/Another program/);
    expect(screen.getByRole('button', { name: /Keys of the search/ }).textContent).toBe('Ctrl+Alt+Space');
  });
});

describe('a window that waits in the background', () => {
  const asks = (count: number) => (nearby.now = { asks: Array(count).fill({}) } as unknown as NearbyState);
  const tell = (state: string) => act(() => heard.get('job')!({ state }));

  it('comes forward once for a question, and for nothing else', () => {
    look.whenLookedAt.mockReturnValue(new Promise(() => undefined));
    asks(0);
    render(createElement(ComesForward));
    tell('running');
    expect(system.comeForward).not.toHaveBeenCalled();
    tell('asking');
    tell('asking');
    expect(system.comeForward).toHaveBeenCalledTimes(1);
  });

  it('does so for files from a computer nearby, and stays where it is once it is seen', async () => {
    look.whenLookedAt.mockReturnValue(new Promise(() => undefined));
    asks(1);
    render(createElement(ComesForward));
    expect(system.comeForward).toHaveBeenCalledTimes(1);
    cleanup();
    look.whenLookedAt.mockResolvedValue(true);
    asks(0);
    render(createElement(ComesForward));
    await settle();
    tell('asking');
    expect(system.comeForward).toHaveBeenCalledTimes(1);
  });
});
