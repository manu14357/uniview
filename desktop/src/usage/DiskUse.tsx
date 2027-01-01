import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { api } from '../api';
import { nameOf } from '../around/places';
import type { Entry } from '../entry';
import { CloseIcon, FolderIcon, ForwardIcon, RefreshIcon } from '../icons';
import { GROUPS, type Group } from '../kinds';
import { stepsOf } from '../pane/crumbs';
import { TrashIcon } from '../pane/icons';
import { folderOf } from '../paths';
import { formatMs, formatSize, plural } from '../state/formats';
import { useHeard } from '../state/useHeard';
import { Badge } from '../Tile';
import type { Job, Point } from '../types';
import type { UsageNode } from './api';
import { Treemap } from './Treemap';
import { entryOf, formatShare, isRest, labelOf, separatorOf, shareOf } from './tree';
import { useDiskUse } from './useDiskUse';
import './usage.css';

export interface DiskUseProps {
  path: string;
  /** Goes to a folder, with something in it selected. */
  onGo: (folder: string, select?: string) => void;
  onTrash: (paths: string[]) => void;
  onMenu: (at: Point, entry: Entry) => void;
  onClose: () => void;
  onProblem: (cause: unknown) => void;
}

const IS_MAC = typeof navigator !== 'undefined' && /Mac/.test(navigator.userAgent);
const CAN_FOCUS = 'button:not(:disabled), [tabindex]:not([tabindex="-1"])';
const LEGEND: [group: Group, label: string][] = [...GROUPS.filter(([group]) => group !== 'text'), ['video', 'Videos and sound'], ['other', 'Text and others']];

interface ListProps {
  folder: UsageNode;
  chosen: string | null;
  onChoose: (node: UsageNode) => void;
  onInto: (node: UsageNode) => void;
  onUp: () => void;
  onMenu: (at: Point, node: UsageNode) => void;
}

/** The largest ones in a folder, in order. */
function Largest({ folder, chosen, onChoose, onInto, onUp, onMenu }: ListProps) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const nodes = folder.children;
  const at = nodes.findIndex(({ path }) => path !== '' && path === chosen);
  const show = (index: number) => list.current?.children[index]?.scrollIntoView({ block: 'nearest' });
  useEffect(() => {
    if (at >= 0) show(at);
  }, [at]);
  const last = nodes.length - 1 - (nodes.length && isRest(nodes[nodes.length - 1]) ? 1 : 0);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.ctrlKey || event.metaKey || (event.altKey && event.key !== 'ArrowUp')) return;
    const steps: Record<string, number> = { ArrowUp: at - 1, ArrowDown: at + 1, Home: 0, End: last };
    if (event.key === 'Backspace' || event.altKey) onUp();
    else if (event.key in steps) {
      const next = nodes[Math.min(Math.max(steps[event.key], 0), last)];
      if (next) onChoose(next);
    } else if (event.key === 'Enter' || event.key === 'ArrowRight') {
      if (nodes[at]?.isFolder) onInto(nodes[at]);
    } else if (event.key === 'ArrowLeft') onUp();
    else if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      const row = list.current?.children[at]?.getBoundingClientRect();
      if (row) onMenu({ x: row.left + 30, y: row.bottom }, nodes[at]);
    } else return;
    event.preventDefault();
  };
  return (
    <div ref={list} className="usage-list" role="listbox" aria-label="The largest files and folders here" tabIndex={0} data-first aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined} onKeyDown={onKeyDown}>
      {nodes.map((node, index) => {
        const share = shareOf(node, folder);
        const isOther = isRest(node);
        return (
          <div
            key={node.path || 'rest'}
            id={`${id}-${index}`}
            className="usage-row"
            role="option"
            aria-selected={index === at}
            aria-disabled={isOther || undefined}
            title={node.path || `${plural(node.files, 'file')} and ${plural(node.folders, 'folder')} that are too small to be listed`}
            onClick={() => !isOther && onChoose(node)}
            onDoubleClick={() => node.isFolder && onInto(node)}
            onContextMenu={(event) => {
              event.preventDefault();
              if (!isOther) onMenu({ x: event.clientX, y: event.clientY }, node);
            }}
          >
            {isOther ? <span className="usage-no-badge" /> : <Badge name={node.name} isFolder={node.isFolder} />}
            <span className="usage-name">{labelOf(node)}</span>
            <span className="usage-size">{formatSize(node.size)}</span>
            <span className="usage-share">{formatShare(share)}</span>
            {node.isFolder ? (
              <button
                type="button"
                className="tool usage-into"
                tabIndex={-1}
                title="Look into this folder"
                aria-label={`Look into ${node.name}`}
                onClick={(event) => {
                  event.stopPropagation();
                  onInto(node);
                }}
              >
                <ForwardIcon size={13} />
              </button>
            ) : (
              <span />
            )}
            <span className="usage-bar" aria-hidden="true">
              <span style={{ width: `${share * 100}%` }} />
            </span>
          </div>
        );
      })}
      {!nodes.length && <p className="usage-note">This folder is empty.</p>}
    </div>
  );
}

/** What takes the room on a drive or in a folder. It covers the window, but menus and questions of the window come above it. */
export function DiskUse({ path, onGo, onTrash, onMenu, onClose }: DiskUseProps) {
  const { shown, folder, root, ms, progress, problem, isCounting, go, again, remove } = useDiskUse(path);
  const [chosenPath, setChosen] = useState<string | null>(null);
  const page = useRef<HTMLElement>(null);
  const crumbs = useRef<HTMLElement>(null);
  const steps = useMemo(() => stepsOf(shown, separatorOf(shown)), [shown]);
  // The last one is in view when there is not room for all.
  useLayoutEffect(() => {
    if (crumbs.current) crumbs.current.scrollLeft = crumbs.current.scrollWidth;
  }, [steps]);
  const chosen = useMemo(() => {
    const find = (node: UsageNode): UsageNode | null => {
      for (const child of node.children) {
        const found = child.path === chosenPath ? child : find(child);
        if (found) return found;
      }
      return null;
    };
    return chosenPath && folder ? find(folder) : null;
  }, [folder, chosenPath]);
  const bin = IS_MAC ? 'Trash' : 'Recycle Bin';

  const into = (to: string) => {
    setChosen(null);
    go(to);
  };
  const up = () => {
    if (steps.length < 2) return;
    // The folder that one comes from is the one to look at next.
    go(steps[steps.length - 2].path);
    setChosen(shown);
  };
  const menu = (at: Point, node: UsageNode) => {
    setChosen(node.path);
    onMenu(at, entryOf(node));
  };
  const showInFiles = () => {
    if (!chosen) onGo(shown);
    else onGo(folderOf(entryOf(chosen)), chosen.path);
  };

  // ── What was deleted from here ───────────────────────────────────────────
  const sent = useRef(new Set<string>());
  const trash = (paths: string[]) => {
    paths.forEach((one) => sent.current.add(one));
    onTrash(paths);
  };
  useHeard<Job>('job', ({ kind, state }) => {
    if (!sent.current.size || (kind !== 'trash' && kind !== 'delete') || !(state === 'done' || state === 'failed' || state === 'cancelled')) return;
    // The user may have said no, or some could not be deleted: only what is really gone goes from the picture.
    for (const one of [...sent.current]) {
      api.fileEntry(one).then(
        () => undefined,
        () => {
          if (sent.current.delete(one)) remove([one]);
        },
      );
    }
  });

  // ── Focus and keys ───────────────────────────────────────────────────────
  useLayoutEffect(() => {
    const before = document.activeElement;
    page.current?.focus({ preventScroll: true });
    return () => {
      if (before instanceof HTMLElement && before !== document.body) before.focus({ preventScroll: true });
    };
  }, []);
  const hasFolder = folder !== null;
  useEffect(() => {
    if (hasFolder && (document.activeElement === page.current || document.activeElement === document.body)) page.current?.querySelector<HTMLElement>('[data-first]')?.focus({ preventScroll: true });
  }, [hasFolder]);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      const target = event.target as Element | null;
      // A menu or a question above it has its keys for itself.
      if (event.defaultPrevented || document.querySelector('dialog[open], .menu-level') || (target !== document.body && !page.current?.contains(target))) return;
      if (event.key === 'Escape') {
        event.preventDefault();
        close.current();
      } else if (event.key === 'Tab' && !event.ctrlKey && !event.altKey) {
        const all = [...page.current!.querySelectorAll<HTMLElement>(CAN_FOCUS)].filter((element) => element.tabIndex >= 0);
        const at = all.indexOf(target as HTMLElement);
        if (!all.length || (event.shiftKey ? at > 0 : at >= 0 && at < all.length - 1)) return;
        event.preventDefault();
        all[event.shiftKey ? all.length - 1 : 0].focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const soFar = progress && `${plural(progress.files, 'file')} · ${formatSize(progress.size)}`;
  return (
    <section ref={page} className="usage" role="dialog" aria-modal="true" aria-label="What takes the room" tabIndex={-1} data-own-keys="">
      <header className="usage-head">
        <h1>What takes the room</h1>
        <nav ref={crumbs} className="usage-crumbs" aria-label="Folders above">
          {steps.map((step, i) => (
            <span key={step.path}>
              {i > 0 && <ForwardIcon size={11} />}
              <button type="button" aria-current={i === steps.length - 1 ? 'page' : undefined} title={step.path} onClick={() => i < steps.length - 1 && into(step.path)}>
                {step.name}
              </button>
            </span>
          ))}
        </nav>
        <button type="button" className="tool" title="Count again" aria-label="Count again" onClick={again}>
          <RefreshIcon size={17} />
        </button>
        <button type="button" className="tool" title="Close (Esc)" aria-label="Close" onClick={onClose}>
          <CloseIcon />
        </button>
      </header>
      {folder ? (
        <div className="usage-body">
          <div className="usage-main">
            <Treemap folder={folder} chosen={chosenPath} onInto={(node) => into(node.path)} onChoose={(node) => setChosen(node.path)} onMenu={menu} />
            {!folder.size && <p className="usage-empty">Nothing in here takes any room.</p>}
            <ul className="usage-legend" aria-label="Colours">
              {LEGEND.map(([group, label]) => (
                <li key={group}>
                  <span data-group={group} /> {label}
                </li>
              ))}
            </ul>
          </div>
          <aside className="usage-side">
            <div className="usage-sum">
              <strong>{formatSize(folder.size)}</strong>
              <span>
                {plural(folder.files, 'file')} in {plural(folder.folders, 'folder')}
              </span>
            </div>
            <Largest folder={folder} chosen={chosenPath} onChoose={(node) => setChosen(node.path)} onInto={(node) => into(node.path)} onUp={up} onMenu={menu} />
            <div className="usage-buttons">
              <button type="button" className="button" onClick={showInFiles}>
                <FolderIcon size={15} /> Show in the files
              </button>
              <button type="button" className="button" disabled={!chosen} title={chosen ? chosen.path : 'Choose a file or folder first'} onClick={() => chosen && trash([chosen.path])}>
                <TrashIcon size={15} /> Move to the {bin}
              </button>
            </div>
          </aside>
        </div>
      ) : (
        <div className="usage-wait">
          {problem ? (
            <p role="alert">{problem}</p>
          ) : (
            <>
              <span className="spinner" />
              <strong>Counting “{nameOf(shown)}”…</strong>
              <span className="usage-so-far">{soFar ?? 'Looking at the first folders'}</span>
              <span className="usage-current">{progress?.current}</span>
            </>
          )}
          <button type="button" className="button" onClick={() => (root ? into(root.path) : onClose())}>
            {root ? 'Back' : problem ? 'Close' : 'Stop'}
          </button>
        </div>
      )}
      <footer className="usage-foot" role="status">
        {folder && problem && <span className="usage-problem">{problem}</span>}
        {folder && !problem && <span>{isCounting ? `Looking deeper… ${soFar ?? ''}` : `Counted in ${formatMs(ms)}`}</span>}
        {folder && folder.unread > 0 && <span>{plural(folder.unread, 'folder')} could not be read and {folder.unread === 1 ? 'is' : 'are'} not counted.</span>}
      </footer>
    </section>
  );
}
