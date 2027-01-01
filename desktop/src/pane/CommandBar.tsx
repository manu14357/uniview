import { useMemo, type ReactNode } from 'react';
import { CopyIcon, GridIcon, PackIcon, PanelIcon } from '../icons';
import type { Action, ViewState } from '../types';
import { CutIcon, DownIcon, ExtractIcon, GroupIcon, MoreIcon, NewIcon, PasteIcon, RenameIcon, SortIcon, SplitIcon, TrashIcon } from './icons';
import { MenuButton, type ShowMenu } from './MenuButton';
import { groupActions, hasSizes, sizeActions, sortActions, viewActions, VIEWS } from './viewMenus';

const NEW = ['new-folder', 'new-file'];
/** Always there, and off when they cannot be used: buttons that move are hard to hit. */
const USUAL: [id: string, label: string, icon: ReactNode][] = [
  ['cut', 'Cut', <CutIcon key="cut" />],
  ['copy', 'Copy', <CopyIcon key="copy" />],
  ['paste', 'Paste', <PasteIcon key="paste" />],
  ['rename', 'Rename', <RenameIcon key="rename" />],
  ['trash', 'Delete', <TrashIcon key="trash" />],
];
/** Only there when they can be used. */
const SOMETIMES: [id: string, label: string, icon: ReactNode][] = [
  ['pack', 'Pack', <PackIcon key="pack" />],
  ['extract', 'Unpack', <ExtractIcon key="extract" />],
];
/** These have a button of their own. */
const SHOWN = new Set([...NEW, ...USUAL.map(([id]) => id), ...SOMETIMES.map(([id]) => id), 'sort', 'group', 'split', 'toggle-preview', ...VIEWS.map(([view]) => `view-${view}`)]);

const titleOf = ({ label, keys }: Action) => (keys ? `${label} (${keys})` : label);

/** A button for a command. It is off when the command is not there. */
function Command({ action, label, icon, hasText = false }: { action: Action | undefined; label: string; icon: ReactNode; hasText?: boolean }) {
  return (
    <button type="button" className={hasText ? 'tool pane-command' : 'tool'} title={action ? titleOf(action) : label} aria-label={label} aria-pressed={action?.isOn} disabled={!action || action.isOff} onClick={() => action?.run()}>
      {icon}
      {hasText && <span className="pane-command-text">{label}</span>}
    </button>
  );
}

interface CommandBarProps {
  actions: readonly Action[];
  view: ViewState;
  onView: (change: Partial<ViewState>) => void;
  showMenu: ShowMenu;
}

/** What is done most with the selected files, and how the files are shown. */
export function CommandBar({ actions, view, onView, showMenu }: CommandBarProps) {
  const known = useMemo(() => new Map(actions.map((action) => [action.id, action])), [actions]);
  const canMake = NEW.flatMap((id) => known.get(id) ?? []);
  const rest = actions.filter(({ id }) => !SHOWN.has(id));
  const split = known.get('split');
  const preview = known.get('toggle-preview');
  return (
    <div className="pane-commands" role="toolbar" aria-label="Commands">
      <MenuButton label="New folder or file" text="New" icon={<NewIcon />} className="tool pane-command" isOff={canMake.every(({ isOff }) => isOff)} actions={() => canMake} showMenu={showMenu} />
      <span className="bar-line" />
      {USUAL.map(([id, label, icon]) => (
        <Command key={id} action={known.get(id)} label={label} icon={icon} />
      ))}
      {SOMETIMES.map(([id, label, icon]) => {
        const action = known.get(id);
        return action && !action.isOff && <Command key={id} action={action} label={label} icon={icon} hasText />;
      })}
      <span className="filters-space" />
      <span className="pane-view-wide">
        <ViewTools view={view} onView={onView} showMenu={showMenu} />
      </span>
      <span className="pane-view-narrow">
        <MenuButton label="How files are shown" text="View" icon={<GridIcon />} className="tool pane-command" actions={() => viewActions(view, onView)} showMenu={showMenu} />
      </span>
      {(split || preview) && <span className="bar-line" />}
      {split && <Command action={split} label="Two folders side by side" icon={<SplitIcon />} />}
      {preview && <Command action={preview} label="Preview" icon={<PanelIcon />} />}
      {rest.length > 0 && <MenuButton label="More" icon={<MoreIcon />} actions={() => rest} showMenu={showMenu} />}
    </div>
  );
}

/** Order, groups and the views. */
export function ViewTools({ view, onView, showMenu }: Omit<CommandBarProps, 'actions'>) {
  return (
    <>
      <MenuButton label="Sort by" text="Sort" icon={<SortIcon />} className="tool pane-command" actions={() => sortActions(view, onView)} showMenu={showMenu} />
      <MenuButton label="Group by" text="Group" icon={<GroupIcon />} className="tool pane-command" isOn={view.group !== 'none'} actions={() => groupActions(view, onView)} showMenu={showMenu} />
      <span className="bar-line" />
      {VIEWS.map(([key, label, icon]) => (
        <button key={key} type="button" className="tool" title={label} aria-label={label} aria-pressed={view.view === key} onClick={() => onView({ view: key })}>
          {icon}
        </button>
      ))}
      {hasSizes(view) && <MenuButton label="Size of the pictures" icon={<DownIcon size={14} />} className="tool pane-sizes" actions={() => sizeActions(view, onView)} showMenu={showMenu} />}
    </>
  );
}
