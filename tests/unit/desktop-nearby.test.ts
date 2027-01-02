// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { NearbyState, Transfer } from '../../desktop/src/nearby/api';
import { NearbyAsk, NearbyPanel, NearbyStatus } from '../../desktop/src/nearby/NearbyPanel';
import { amountOf, confirmedOf, headingOf, hereOf, isNameUnsure, progressOf, shareOf, shareOfAll, spacedCode, titleOf } from '../../desktop/src/nearby/words';

/** What the page asks the app for, and what it hears from it. Its own packages are not installed for these tests. */
const app = vi.hoisted(() => ({
  state: vi.fn(),
  set: vi.fn(),
  setFolder: vi.fn(),
  send: vi.fn(),
  answer: vi.fn(),
  confirm: vi.fn(),
  cancel: vi.fn(),
  tryAgain: vi.fn(),
  forgetTrusted: vi.fn(),
  forgetTransfer: vi.fn(),
}));
const pickFolder = vi.hoisted(() => vi.fn());
const heard = vi.hoisted(() => new Set<(payload: unknown) => void>());
vi.mock('../../desktop/src/nearby/api', () => ({ nearbyApi: app }));
vi.mock('../../desktop/src/api', () => ({ api: { pickFolder } }));
vi.mock('../../desktop/src/state/useHeard', async () => {
  const { useEffect, useRef } = await import('react');
  return {
    useHeard: (_: string, tell: (payload: unknown) => void) => {
      const latest = useRef(tell);
      useEffect(() => {
        latest.current = tell;
      });
      useEffect(() => {
        const listener = (payload: unknown) => latest.current(payload);
        heard.add(listener);
        return () => void heard.delete(listener);
      }, []);
    },
  };
});

const OFF: NearbyState = { isOn: false, name: 'My PC', folder: 'C:\\Downloads\\UniView', trusted: [], known: [], others: [], asks: [], transfers: [], problem: '' };
const ON: NearbyState = { ...OFF, isOn: true, others: [{ id: 'aa', name: 'Ben', isTrusted: false, isKnown: false }] };
const transfer = (more: Partial<Transfer> = {}): Transfer => ({ id: 1, name: 'Ben', isSending: true, state: 'running', code: '012345', isOtherKey: false, files: 1, allFiles: 3, bytes: 2e9, allBytes: 8e9, here: 0, speed: 100e6, ms: 20_000, problem: '', made: [], ...more });
const ask = { id: 7, name: 'Ben', code: '012345', isReady: true, files: 12, bytes: 1.2e9, here: 0, names: ['a', 'b', 'c', 'd', 'e'] };

const tell = (next: NearbyState) => act(async () => heard.forEach((listener) => listener(next)));
const show = (element: Parameters<typeof render>[0]) => act(async () => void render(element));

beforeAll(() => {
  // jsdom has no dialogs yet.
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});
beforeEach(() => {
  Object.values(app).forEach((mock) => mock.mockReset().mockResolvedValue(undefined));
  app.state.mockResolvedValue(OFF);
  pickFolder.mockReset();
});
afterEach(cleanup);

describe('the words of Nearby', () => {
  it('say what is sent and received', () => {
    expect([headingOf([]), headingOf(['C:\\a\\b.stp']), headingOf(['a', 'b', 'c'])]).toEqual(['Nearby', 'Send “b.stp” to…', 'Send 3 files to…']);
    expect(titleOf(transfer())).toBe('Sending 3 files to Ben');
    expect(titleOf(transfer({ isSending: false, state: 'done', files: 3, ms: 842 }))).toBe('Received 3 files from Ben in 842 ms');
    expect([titleOf(transfer({ state: 'waiting', code: '' })), titleOf(transfer({ state: 'waiting' })), titleOf(transfer({ state: 'refused' }))]).toEqual(['Calling Ben', 'Waiting for Ben', 'Ben did not accept it']);
    expect([amountOf(ask), amountOf({ ...ask, files: 0, bytes: 0 }), spacedCode('012345')]).toEqual(['12 files, 1.2 GB', 'only empty folders', '012 345']);
  });
  it('say how far it is', () => {
    expect(progressOf(transfer())).toBe('2.0 GB of 8.0 GB · 100 MB/s · 1 min left');
    expect(progressOf(transfer({ bytes: 0, speed: 0 }))).toBe('0 B of 8.0 GB');
    expect([shareOf(transfer()), shareOf(transfer({ allBytes: 0, bytes: 0 })), shareOf(transfer({ allBytes: 0, allFiles: 0 }))]).toEqual([0.25, 1 / 3, 0]);
    expect([shareOfAll([]), shareOfAll([transfer({ state: 'done' })]), shareOfAll([transfer(), transfer({ bytes: 6e9 })])]).toEqual([null, null, 0.5]);
  });
  it('say what is there already', () => {
    expect([hereOf({ here: 12, files: 40 }), hereOf({ here: 1, files: 1 }, true), hereOf({ here: 0, files: 40 })]).toEqual(['12 of 40 files are here already', '1 of 1 file is there already', '']);
    expect(titleOf(transfer({ state: 'broken' }))).toBe('Sending 3 files to Ben');
    expect(shareOfAll([transfer({ state: 'broken' })])).toBe(0.25);
  });
  it('warn of names that are there twice', () => {
    const [ben] = ON.others;
    const other = { id: 'bb', name: 'ben ', isTrusted: false, isKnown: false };
    expect(isNameUnsure(ben, ON)).toBe(false);
    expect(isNameUnsure(ben, { ...ON, others: [ben, other] })).toBe(true);
    expect(isNameUnsure(ben, { ...ON, trusted: [{ key: 'k', name: 'Ben' }] })).toBe(true);
    expect(isNameUnsure(ben, { ...ON, known: [{ key: 'k', name: 'Ben' }] })).toBe(true);
    expect(isNameUnsure({ ...ben, isTrusted: true }, { ...ON, others: [ben, other] })).toBe(false);
    expect(isNameUnsure({ ...ben, isKnown: true }, { ...ON, others: [ben, other] })).toBe(false);
  });
  it('name each confirmed computer once', () => {
    const [ben, eve] = [{ key: 'k', name: 'Ben' }, { key: 'e', name: 'Eve' }];
    expect(confirmedOf({ trusted: [ben], known: [eve, ben] })).toEqual([{ ...ben, isTrusted: true }, { ...eve, isTrusted: false }]);
  });
});

describe('the panel', () => {
  const does = () => ({ onClose: vi.fn(), onShow: vi.fn(), onProblem: vi.fn() });

  it('is off until it is turned on, and then sends with one click', async () => {
    await show(createElement(NearbyPanel, { paths: ['C:\\a.stp', 'C:\\b.stp'], ...does() }));
    const turn = screen.getByRole('switch', { name: 'Nearby is off' });
    expect(turn.getAttribute('aria-checked')).toBe('false');
    expect(screen.queryByText(/Looking for other computers/)).toBeNull();
    await act(async () => fireEvent.click(turn));
    expect(app.set.mock.calls).toEqual([[true, 'My PC']]);
    await tell({ ...ON, others: [] });
    expect(screen.getByText(/Looking for other computers/)).toBeTruthy();
    await tell(ON);
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Send to Ben' })));
    expect(app.send.mock.calls).toEqual([['aa', ['C:\\a.stp', 'C:\\b.stp']]]);
  });

  it('shows the code while it waits, then how far it is, then what came', async () => {
    const calls = does();
    await show(createElement(NearbyPanel, { paths: [], ...calls }));
    await tell({ ...ON, transfers: [transfer({ state: 'waiting' })] });
    expect(screen.getByText('012 345')).toBeTruthy();
    await tell({ ...ON, transfers: [transfer()] });
    expect(screen.queryByText('012 345')).toBeNull();
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('25');
    await act(async () => fireEvent.click(screen.getByRole('button', { name: /^Cancel/ })));
    expect(app.cancel.mock.calls).toEqual([[1]]);
    await tell({ ...ON, transfers: [transfer({ isSending: false, state: 'done', made: ['C:\\got\\a'] })] });
    fireEvent.click(screen.getByRole('button', { name: 'Show' }));
    expect(calls.onShow).toHaveBeenCalledWith('C:\\got\\a');
    await act(async () => fireEvent.click(screen.getByRole('button', { name: /^Put away/ })));
    expect(app.forgetTransfer.mock.calls).toEqual([[1]]);
  });

  it('goes on after a break, and at once when the user wants it', async () => {
    await show(createElement(NearbyPanel, { paths: [], ...does() }));
    await tell({ ...ON, transfers: [transfer({ state: 'broken', speed: 0, here: 1 })] });
    expect(screen.getByText('The connection broke. Trying again…')).toBeTruthy();
    expect(screen.getByText(/^1 of 3 files are there already/)).toBeTruthy();
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('25');
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Try again now' })));
    expect(app.tryAgain.mock.calls).toEqual([[1]]);
    await act(async () => fireEvent.click(screen.getByRole('button', { name: /^Cancel/ })));
    expect(app.cancel.mock.calls).toEqual([[1]]);
    // The one who sends makes the connection, so there is nothing to click on the other side.
    await tell({ ...ON, transfers: [transfer({ state: 'broken', isSending: false })] });
    expect(screen.getByText(/as soon as Ben is in the network again/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Try again now' })).toBeNull();
    await tell({ ...ON, transfers: [transfer()] });
    expect(screen.queryByText(/The connection broke/)).toBeNull();
  });

  it('asks at the first contact whether the number is the same', async () => {
    await show(createElement(NearbyPanel, { paths: ['C:\\a.stp'], ...does() }));
    await tell({ ...ON, transfers: [transfer({ state: 'confirming' })] });
    expect(screen.getByText('012 345')).toBeTruthy();
    expect(screen.getByText('Does the other screen show the same number?')).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Yes, send' })));
    expect(app.confirm.mock.calls).toEqual([[1, true]]);
    await tell({ ...ON, transfers: [transfer({ id: 2, state: 'confirming', isOtherKey: true })] });
    expect(screen.getByRole('alert').textContent).toContain('this is another one');
    await act(async () => fireEvent.click(screen.getByRole('button', { name: 'No, cancel' })));
    expect(app.confirm.mock.calls[1]).toEqual([2, false]);
  });

  it('changes the name, the folder and who is trusted', async () => {
    const calls = does();
    pickFolder.mockResolvedValue('D:\\new');
    await show(createElement(NearbyPanel, { paths: [], ...calls }));
    await tell({ ...ON, trusted: [{ key: 'k', name: 'Ben' }] });
    const field = screen.getByLabelText('Name of this computer');
    fireEvent.change(field, { target: { value: ' Anna ' } });
    await act(async () => fireEvent.blur(field));
    await act(async () => fireEvent.blur(field));
    expect(app.set.mock.calls).toEqual([[true, 'Anna']]);
    await act(async () => fireEvent.click(screen.getByRole('button', { name: /^Choose the folder/ })));
    expect(app.setFolder.mock.calls).toEqual([['D:\\new']]);
    await act(async () => fireEvent.click(screen.getByText('Forget')));
    expect(app.forgetTrusted.mock.calls).toEqual([['k']]);
    app.forgetTrusted.mockRejectedValueOnce('no');
    await act(async () => fireEvent.click(screen.getByText('Forget')));
    expect(calls.onProblem).toHaveBeenCalledWith('no');
  });
});

describe('a request', () => {
  it('comes to the front with Refuse chosen', async () => {
    await show(createElement(NearbyAsk, { onProblem: vi.fn() }));
    expect(screen.queryByRole('dialog')).toBeNull();
    await tell({ ...ON, asks: [ask] });
    expect(screen.getByText('012 345')).toBeTruthy();
    expect(screen.getByText('12 files, 1.2 GB')).toBeTruthy();
    expect(document.activeElement?.textContent).toBe('Refuse');
    await act(async () => fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' }));
    expect(app.answer.mock.calls).toEqual([[7, false, false]]);
    await tell(ON);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows only the number until the other user has compared it', async () => {
    await show(createElement(NearbyAsk, { onProblem: vi.fn() }));
    await tell({ ...ON, asks: [{ ...ask, isReady: false, files: 0, bytes: 0, names: [] }] });
    expect(screen.getByText('012 345')).toBeTruthy();
    expect(screen.getByText(/^Compare this number with the other screen/)).toBeTruthy();
    expect([screen.queryByText('Accept'), screen.queryByRole('checkbox'), screen.queryByText(/files/)]).toEqual([null, null, null]);
    expect(document.activeElement?.textContent).toBe('Refuse');
    // It turns into the whole question, and the focus stays where it was.
    await tell({ ...ON, asks: [ask] });
    expect(screen.getByText('Accept')).toBeTruthy();
    expect(screen.getByText('12 files, 1.2 GB')).toBeTruthy();
    expect(document.activeElement?.textContent).toBe('Refuse');
  });

  it('says what is here already', async () => {
    await show(createElement(NearbyAsk, { onProblem: vi.fn() }));
    await tell({ ...ON, asks: [{ ...ask, here: 5 }] });
    expect(screen.getByText('5 of 12 files are here already. Only the rest is received.')).toBeTruthy();
  });

  it('is accepted once, and trusts only with the tick', async () => {
    await show(createElement(NearbyAsk, { onProblem: vi.fn() }));
    await tell({ ...ON, asks: [ask, { ...ask, id: 8, name: 'Eve' }] });
    fireEvent.click(screen.getByRole('checkbox'));
    const accept = screen.getByText('Accept');
    await act(async () => fireEvent.click(accept));
    await act(async () => fireEvent.click(accept));
    expect(app.answer.mock.calls).toEqual([[7, true, true]]);
    // The next one begins without the tick.
    await tell({ ...ON, asks: [{ ...ask, id: 8, name: 'Eve' }] });
    expect(screen.getByText('Eve wants to send you something')).toBeTruthy();
    expect(screen.getByRole<HTMLInputElement>('checkbox').checked).toBe(false);
  });
});

it('shows a small button only while something is on its way', async () => {
  const onOpen = vi.fn();
  await show(createElement(NearbyStatus, { onOpen }));
  expect(screen.queryByRole('button')).toBeNull();
  await tell({ ...ON, transfers: [transfer(), transfer({ id: 2, state: 'done' })] });
  fireEvent.click(screen.getByRole('button', { name: 'Sending 3 files to Ben, 25 percent' }));
  expect(onOpen).toHaveBeenCalledOnce();
});
