// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Entry } from '../../desktop/src/entry';
import { TAGS } from '../../desktop/src/tags/tags';
import type { AskedStep } from '../../desktop/src/tidy/plan';
import { TidyDialog } from '../../desktop/src/tidy/TidyDialog';

const FOLDER = 'C:\\Downloads';
const entry = (name: string, more: Partial<Entry> = {}): Entry => ({ name, path: `${FOLDER}\\${name}`, isFolder: false, size: 10, modified: 1_700_000_000_000, ...more });
const state = vi.hoisted(() => ({ files: [] as unknown[], hasBin: true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), Channel: class {} }));
vi.mock('../../desktop/src/api', () => ({
  api: {
    safety: () => Promise.resolve({ hasBin: state.hasBin, isNetwork: false }),
    listFolder: (path: string) => (path === FOLDER ? Promise.resolve({ entries: state.files, isCut: false }) : Promise.reject(new Error('It is not there.'))),
  },
  urlOf: () => '',
}));

beforeEach(() => {
  localStorage.clear();
  HTMLDialogElement.prototype.showModal = function show() {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function close() {
    this.open = false;
  };
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  state.files = [entry('a.pdf'), entry('b.jpg'), entry('hidden.txt', { isHidden: true })];
  state.hasBin = true;
});
afterEach(cleanup);

function show() {
  const onRun = vi.fn<(folder: string, steps: AskedStep[]) => Promise<boolean>>(() => Promise.resolve(true));
  const onClose = vi.fn();
  render(<TidyDialog folder={FOLDER} isMac={false} tags={{ tags: TAGS, of: () => [] }} onRun={onRun} onPickFolder={() => Promise.resolve(null)} onClose={onClose} />);
  return { onRun, onClose };
}

it('does only what was seen and is still ticked', async () => {
  const { onRun, onClose } = show();
  fireEvent.click(screen.getByText('Downloads by kind'));
  fireEvent.click(screen.getByText('Preview'));
  const table = await screen.findByRole('listbox');
  expect(screen.getAllByRole('option').map((one) => one.getAttribute('aria-label'))).toEqual(['a.pdf moves to Documents, Downloads by kind', 'b.jpg moves to Images, Downloads by kind']);
  expect(onRun).not.toHaveBeenCalled();
  fireEvent.keyDown(table, { key: 'ArrowDown' });
  fireEvent.keyDown(table, { key: ' ' });
  fireEvent.click(screen.getByText('Tidy up 1 file'));
  await waitFor(() => expect(onClose).toHaveBeenCalled());
  expect(onRun.mock.calls).toEqual([[FOLDER, [{ path: `${FOLDER}\\a.pdf`, size: 10, modified: 1_700_000_000_000, isFolder: false, deed: { does: 'move', to: `${FOLDER}\\Documents\\a.pdf` } }]]]);
});

it('tells at the field what is missing, and keeps the rules', async () => {
  show();
  fireEvent.click(screen.getByText('New rule'));
  const field = screen.getByLabelText('Endings');
  expect(field.getAttribute('aria-invalid')).toBeNull();
  fireEvent.click(screen.getByText('Preview'));
  expect(field.getAttribute('aria-invalid')).toBe('true');
  expect(screen.getByText('Type one or more endings, such as pdf, docx.')).toBeTruthy();
  expect(screen.queryByRole('listbox')).toBeNull();
  fireEvent.change(field, { target: { value: 'pdf' } });
  cleanup();
  show();
  expect(await screen.findByText('1 file')).toBeTruthy();
  expect(screen.getByText('If it ends in .pdf, move it to {kind}')).toBeTruthy();
});

it('offers no bin where there is none', async () => {
  state.hasBin = false;
  show();
  await waitFor(() => expect((screen.getByText(/^Old installers/).closest('button') as HTMLButtonElement).disabled).toBe(true));
});
