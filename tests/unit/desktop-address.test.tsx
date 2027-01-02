// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { GroupList } from '../../desktop/src/groups/GroupList';
import { GroupsDialog } from '../../desktop/src/groups/GroupsDialog';
import { AddressBar } from '../../desktop/src/pane/AddressBar';
import { withSaved } from '../../desktop/src/state/groups';
import { firstTabs } from '../../desktop/src/state/tabs';

const listFolder = vi.hoisted(() => vi.fn());
vi.mock('../../desktop/src/api', () => ({ api: { listFolder } }));

beforeEach(() => {
  HTMLDialogElement.prototype.showModal = vi.fn();
  HTMLDialogElement.prototype.close = vi.fn();
});
afterEach(() => {
  cleanup();
  listFolder.mockReset();
});

describe('the line for the address', () => {
  const show = () => {
    const [onGo, onText] = [vi.fn(), vi.fn()];
    render(<AddressBar path="C:\Work" separator={'\\'} parent={'C:\\'} history={{ back: [], forward: [] }} showsHidden={false} dropTarget={null} isTyping onTyping={vi.fn()} onLeave={vi.fn()} onBack={vi.fn()} onForward={vi.fn()} onGo={onGo} onText={onText} showMenu={vi.fn()} />);
    return { onGo, onText, field: screen.getByRole('combobox') };
  };

  it('hands over what is typed only with Enter, as it is', () => {
    const { onGo, onText, field } = show();
    fireEvent.change(field, { target: { value: 'notepad "a b.txt"' } });
    fireEvent.keyDown(field, { key: 'Tab' });
    fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(onText).not.toHaveBeenCalled();
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(onText).toHaveBeenCalledExactlyOnceWith('notepad "a b.txt"');
    expect(onGo).not.toHaveBeenCalled();
  });

  it('goes to a folder that was chosen, and starts nothing', async () => {
    listFolder.mockResolvedValue({ entries: [{ name: 'cmd', path: 'C:\\cmd', isFolder: true, size: 0, modified: 0 }] });
    const { onGo, onText, field } = show();
    fireEvent.change(field, { target: { value: 'C:\\c' } });
    await screen.findByRole('option');
    fireEvent.keyDown(field, { key: 'ArrowDown' });
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(onGo).toHaveBeenCalledExactlyOnceWith('C:\\cmd');
    expect(onText).not.toHaveBeenCalled();
  });
});

describe('groups of tabs', () => {
  const groups = withSaved(withSaved([], 'Work', firstTabs('C:\\Work')), 'Home', firstTabs(null));

  it('open with a click, in a new window with the middle button, and move with the keys', () => {
    const [onOpen, onWindow, onMenu, onMove] = [vi.fn(), vi.fn(), vi.fn(), vi.fn()];
    render(<GroupList groups={groups} onOpen={onOpen} onWindow={onWindow} onMenu={onMenu} onMove={onMove} />);
    const row = screen.getByRole('button', { name: 'Work, 1 tab' });
    expect(row.title).toBe('C:\\Work');
    fireEvent.click(row);
    expect(onOpen).toHaveBeenCalledExactlyOnceWith(groups[0]);
    fireEvent(row, new MouseEvent('auxclick', { bubbles: true, button: 1 }));
    expect(onWindow).toHaveBeenCalledExactlyOnceWith(groups[0]);
    fireEvent.contextMenu(row);
    expect(onMenu).toHaveBeenCalledOnce();
    fireEvent.keyDown(row, { key: 'ArrowUp', ctrlKey: true, shiftKey: true });
    expect(onMove).not.toHaveBeenCalled();
    fireEvent.keyDown(row, { key: 'ArrowDown', ctrlKey: true, shiftKey: true });
    expect(onMove).toHaveBeenCalledExactlyOnceWith(0, 1);
  });

  it('say when a name is taken before they replace anything', () => {
    const onDone = vi.fn();
    render(<GroupsDialog groups={groups} tabs={firstTabs('C:\\New').all} group={null} onDone={onDone} />);
    const field = screen.getByLabelText('Name of the group');
    expect(screen.getByText('Save').hasAttribute('disabled')).toBe(true);
    fireEvent.change(field, { target: { value: ' work' } });
    expect(screen.getByText(/take the place of those in “Work”/)).toBeTruthy();
    fireEvent.click(screen.getByText('Replace'));
    expect(onDone).toHaveBeenCalledExactlyOnceWith('work');
  });

  it('do not take the name of another one', () => {
    const onDone = vi.fn();
    render(<GroupsDialog groups={groups} tabs={[]} group={groups[0]} onDone={onDone} />);
    fireEvent.change(screen.getByLabelText('Name of the group'), { target: { value: 'home' } });
    fireEvent.submit(screen.getByLabelText('Name of the group'));
    expect(screen.getByText(/Choose another name/)).toBeTruthy();
    expect(onDone).not.toHaveBeenCalled();
  });
});
