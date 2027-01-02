// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, within } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Duplicates, Twin, Twins } from '../../desktop/src/duplicates/api';
import { copiesOf, FIRST_CHOICE, freedBy, keep, keptOf, toggle, without, withRule, type Choice } from '../../desktop/src/duplicates/choice';
import { DuplicateFiles } from '../../desktop/src/duplicates/DuplicateFiles';
import { DEFAULTS } from '../../desktop/src/state/settings';

const app = vi.hoisted(() => ({ find: vi.fn(), stop: vi.fn(async () => undefined), check: vi.fn(), goneFiles: vi.fn() }));
vi.mock('../../desktop/src/duplicates/api', () => ({ duplicatesApi: app }));
const heard = vi.hoisted(() => new Map<string, (payload: unknown) => void>());
vi.mock('../../desktop/src/state/useHeard', () => ({ useHeard: (name: string, tell: (payload: unknown) => void) => void heard.set(name, tell) }));
const safety = vi.hoisted(() => vi.fn());
vi.mock('../../desktop/src/api', () => ({ api: { safety }, urlOf: () => '' }));
vi.mock('../../desktop/src/Tile', () => ({ Badge: () => null }));

const twin = (path: string, modified = 1, created = 1, hasOtherNames = false): Twin => ({ path, name: path.split('\\').pop()!, modified, created, hasOtherNames });
const PLAN: Twins = { size: 100, files: [twin('C:\\w\\copies\\plan.dwg', 5, 9), twin('C:\\w\\plan.dwg', 5, 2), twin('C:\\w\\z\\new plan.dwg', 8, 3)] };
const BOLT: Twins = { size: 10, files: [twin('C:\\w\\bolt.stp', 3), twin('C:\\w\\copies\\bolt.stp', 2, 1, true)] };
const choose = (more: Partial<Choice>): Choice => ({ ...FIRST_CHOICE, ...more });

describe('the one that stays', () => {
  it('follows the rule', () => {
    expect(keptOf(PLAN, FIRST_CHOICE)).toBe('C:\\w\\plan.dwg');
    expect(keptOf(PLAN, choose({ rule: 'newest' }))).toBe('C:\\w\\z\\new plan.dwg');
    expect(keptOf(PLAN, choose({ rule: 'shortest' }))).toBe('C:\\w\\plan.dwg');
    const first = withRule(FIRST_CHOICE, 'folder', 'c:/w/COPIES');
    expect([keptOf(PLAN, first), keptOf(BOLT, first)]).toEqual(['C:\\w\\copies\\plan.dwg', 'C:\\w\\copies\\bolt.stp']);
    // A folder of which the name only begins the same is another one.
    expect(keptOf(PLAN, withRule(FIRST_CHOICE, 'folder', 'C:\\w\\cop'))).toBe('C:\\w\\plan.dwg');
    // With the same times the path decides, however they are listed.
    const same: Twins = { size: 1, files: [twin('C:\\bb'), twin('C:\\a'), twin('C:\\b')] };
    for (const rule of ['oldest', 'newest', 'shortest'] as const) expect(keptOf(same, choose({ rule }))).toBe('C:\\a');
  });

  it('is what the user chose, until another rule is chosen', () => {
    const own = keep(FIRST_CHOICE, PLAN, 'C:\\w\\z\\new plan.dwg');
    expect(keptOf(PLAN, own)).toBe('C:\\w\\z\\new plan.dwg');
    expect(copiesOf([PLAN], own).sets).toEqual([{ keep: 'C:\\w\\z\\new plan.dwg', copies: ['C:\\w\\copies\\plan.dwg', 'C:\\w\\plan.dwg'] }]);
    expect(keptOf(PLAN, withRule(own, 'oldest'))).toBe('C:\\w\\plan.dwg');
    // Once that one is gone, the rule is good again.
    expect(keptOf(without([PLAN], new Set(['C:\\w\\z\\new plan.dwg']))[0], own)).toBe('C:\\w\\plan.dwg');
  });

  it('is never among the copies', () => {
    const all = [PLAN, BOLT];
    expect(copiesOf(all, FIRST_CHOICE)).toMatchObject({ count: 3, bytes: 210 });
    let choice = FIRST_CHOICE;
    for (const { path } of PLAN.files) choice = toggle(choice, path);
    expect(copiesOf(all, choice).sets.map(({ copies }) => copies)).toEqual([['C:\\w\\bolt.stp']]);
    for (const { path } of PLAN.files) choice = toggle(choice, path);
    for (const group of all) {
      for (const { path } of group.files) {
        const { sets } = copiesOf([group], keep(choice, group, path));
        expect(sets).toEqual([{ keep: path, copies: group.files.map((file) => file.path).filter((other) => other !== path) }]);
      }
    }
  });

  it('counts no room for a file that is in other places too', () => {
    expect(copiesOf([BOLT], choose({ rule: 'newest' }))).toMatchObject({ count: 1, bytes: 0 });
    expect(freedBy(PLAN)).toBe(200);
  });

  it('leaves no group of one', () => {
    expect(without([PLAN, BOLT], new Set(['C:\\w\\bolt.stp', 'C:\\w\\plan.dwg'])).map(({ files }) => files.length)).toEqual([2]);
    const all = [PLAN];
    expect(without(all, new Set(['C:\\other']))[0]).toBe(PLAN);
  });
});

describe('the page', () => {
  const found = (groups: Twins[]): Duplicates => ({ groups, files: 40, online: 2, unread: 0, changed: 0, isCut: false, ms: 12 });
  const settle = () => act(async () => undefined);
  const show = async () => {
    const does = { onGo: vi.fn(), onTrash: vi.fn(), onMenu: vi.fn(), onClose: vi.fn() };
    const view = render(createElement(DuplicateFiles, { paths: ['C:\\w'], settings: DEFAULTS, isMac: false, ...does }));
    await settle();
    return { ...view, does };
  };
  beforeEach(() => {
    for (const call of [app.find, app.check, app.goneFiles, app.stop]) call.mockReset();
    app.stop.mockResolvedValue(undefined);
    safety.mockResolvedValue({ hasBin: true, isNetwork: false });
  });
  afterEach(cleanup);

  it('lets copies go after they were compared once more', async () => {
    app.find.mockResolvedValue(found([PLAN, BOLT]));
    const { does, getByText, getByLabelText, getAllByRole, findByText } = await show();
    expect(app.find.mock.calls.map(([, ...rest]) => rest)).toEqual([[['C:\\w'], 1024, false]]);
    expect(getByText(/Left out: 2 only in the cloud/)).toBeTruthy();
    const kept = getByLabelText('Delete C:\\w\\plan.dwg') as HTMLInputElement;
    expect([kept.checked, kept.disabled]).toEqual([false, true]);
    fireEvent.click(getByLabelText('Keep C:\\w\\copies\\plan.dwg'));
    fireEvent.click(getByLabelText('Delete C:\\w\\z\\new plan.dwg'));
    // For each group one box is off.
    expect(getAllByRole('checkbox').filter((box) => (box as HTMLInputElement).disabled)).toHaveLength(2);

    app.check.mockResolvedValue({ same: ['C:\\w\\plan.dwg'], other: ['C:\\w\\bolt.stp'] });
    fireEvent.click(getByText('Move 2 copies to the Recycle Bin (110 B)'));
    await settle();
    expect(app.check.mock.calls[0][1]).toEqual([
      { keep: 'C:\\w\\copies\\plan.dwg', copies: ['C:\\w\\plan.dwg'] },
      { keep: 'C:\\w\\copies\\bolt.stp', copies: ['C:\\w\\bolt.stp'] },
    ]);
    expect(does.onTrash.mock.calls).toEqual([[['C:\\w\\plan.dwg']]]);
    await findByText('1 file is not the same any more and stays.');

    app.goneFiles.mockResolvedValue(['C:\\w\\plan.dwg', 'C:\\w\\bolt.stp']);
    await act(async () => heard.get('job')!({ kind: 'trash', state: 'done' }));
    expect(getAllByRole('group')).toHaveLength(1);
  });

  it('keeps what is in a folder, and shows a file there', async () => {
    app.find.mockResolvedValue(found([PLAN, BOLT]));
    const { does, getAllByText, getByLabelText, getByRole, getAllByRole } = await show();
    fireEvent.click(getAllByText('C:\\w\\copies')[0]);
    for (const name of ['plan.dwg', 'bolt.stp']) expect((getByLabelText(`Keep C:\\w\\copies\\${name}`) as HTMLInputElement).checked).toBe(true);
    expect(within(getByRole('combobox', { name: 'Keep' })).getByText('The one in “copies”')).toBeTruthy();
    fireEvent.change(getByRole('combobox', { name: 'Keep' }), { target: { value: 'newest' } });
    expect((getByLabelText('Keep C:\\w\\z\\new plan.dwg') as HTMLInputElement).checked).toBe(true);
    fireEvent.click(getAllByRole('button', { name: 'Show bolt.stp in the files' })[0]);
    expect(does.onGo).toHaveBeenCalledWith('C:\\w', 'C:\\w\\bolt.stp');
  });

  it('deletes nothing that is not shown', async () => {
    const many = Array.from({ length: 250 }, (_, i): Twins => ({ size: 1000, files: [twin(`C:\\w\\${i}`), twin(`C:\\w\\copies\\${i}`)] }));
    app.find.mockResolvedValue(found(many));
    const { getByText, queryByText } = await show();
    expect(getByText(/^Move 200 copies/)).toBeTruthy();
    fireEvent.click(getByText('Show more'));
    expect(getByText(/^Move 250 copies/)).toBeTruthy();
    expect(queryByText('Show more')).toBeNull();
  });

  it('asks before a network drive is read', async () => {
    safety.mockResolvedValue({ hasBin: false, isNetwork: true });
    app.find.mockReturnValue(new Promise(() => undefined));
    const { getByText, unmount } = await show();
    expect(app.find).not.toHaveBeenCalled();
    fireEvent.click(getByText('Look for them'));
    await settle();
    const [id] = app.find.mock.calls[0];
    act(() => heard.get('duplicates')!({ id, step: 'reading', files: 1, allFiles: 4, bytes: 5e6, allBytes: 1e7, current: 'N:\\a' }));
    expect(getByText('1 of 4 files · 5.0 MB of 10 MB')).toBeTruthy();
    unmount();
    expect(app.stop).toHaveBeenCalledWith(id);
  });

  it('can be stopped while it compares once more, and then deletes nothing', async () => {
    app.find.mockResolvedValue(found([PLAN]));
    let give: (checked: unknown) => void = () => undefined;
    app.check.mockReturnValue(new Promise((resolve) => (give = resolve)));
    const { does, getByText } = await show();
    fireEvent.click(getByText(/^Move 2 copies/));
    await settle();
    fireEvent.click(getByText('Stop'));
    await act(async () => give({ same: ['C:\\w\\copies\\plan.dwg'], other: [] }));
    expect(app.stop).toHaveBeenCalledWith(app.check.mock.calls[0][0]);
    expect(does.onTrash).not.toHaveBeenCalled();
    expect(getByText(/^Move 2 copies/)).toBeTruthy();
  });

  it('says when there is nothing, and what is wrong', async () => {
    app.find.mockResolvedValue(found([]));
    const first = await show();
    expect(first.getByText('There are no duplicate files here.')).toBeTruthy();
    cleanup();
    app.find.mockRejectedValue('You may not look into “w”.');
    const second = await show();
    expect(second.getByRole('alert').textContent).toBe('You may not look into “w”.');
    fireEvent.keyDown(window.document.body, { key: 'Escape' });
    expect(second.does.onClose).toHaveBeenCalled();
  });
});
