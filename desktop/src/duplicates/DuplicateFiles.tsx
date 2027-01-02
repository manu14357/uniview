import { memo, useEffect, useId, useMemo, useRef, useState } from 'react';
import { api } from '../api';
import { nameOf } from '../around/places';
import { useFullPage } from '../around/useFullPage';
import type { Entry } from '../entry';
import { CloseIcon, FolderIcon, RefreshIcon } from '../icons';
import { TrashIcon } from '../pane/icons';
import { folderOf } from '../paths';
import { formatDate, formatMs, formatSize, plural } from '../state/formats';
import type { Settings } from '../state/settings';
import { useHeard } from '../state/useHeard';
import { Badge } from '../Tile';
import type { Job, Point } from '../types';
import { duplicatesApi, type DuplicatesProgress, type Twin, type Twins } from './api';
import { copiesOf, FIRST_CHOICE, freedBy, keep, keptOf, keyOf, toggle, withRule, type Choice, type Rule } from './choice';
import { useDuplicates } from './useDuplicates';
import '../usage/usage.css';
import './duplicates.css';

export interface DuplicateFilesProps {
  /** The folders to look through, with all that is in them. */
  paths: readonly string[];
  settings: Pick<Settings, 'dates' | 'sizes' | 'searchesHidden' | 'showsHidden'>;
  isMac: boolean;
  /** Goes to a folder, with something in it selected. */
  onGo: (folder: string, select: string) => void;
  onTrash: (paths: string[]) => void;
  onMenu: (at: Point, entry: Entry) => void;
  onClose: () => void;
}

/** So many groups are shown, and more when the user asks. What is not shown is never deleted. */
const SHOWN = 200;
const LEAST: [bytes: number, label: string][] = [
  [1, 'All'],
  [1024, 'From 1 KB'],
  [1e6, 'From 1 MB'],
  [1e8, 'From 100 MB'],
];
const RULES: [rule: Rule, label: string][] = [
  ['oldest', 'The oldest'],
  ['newest', 'The newest'],
  ['shortest', 'The one with the shortest path'],
];
const STEPS: Record<DuplicatesProgress['step'], string> = {
  looking: 'Looking for files of the same size',
  comparing: 'Comparing how they begin and end',
  reading: 'Comparing all that is in them',
  checking: 'Comparing once more, byte by byte',
};

const entryOf = ({ name, path, modified, created }: Twin, size: number): Entry => ({ name, path, isFolder: false, size, modified, created });

function soFar({ step, files, allFiles, bytes, allBytes }: DuplicatesProgress): string {
  if (step === 'looking') return plural(files, 'file');
  const ofFiles = `${files.toLocaleString('en-US')} of ${plural(allFiles, 'file')}`;
  return allBytes ? `${ofFiles} · ${formatSize(bytes)} of ${formatSize(allBytes)}` : ofFiles;
}

function Bar({ progress }: { progress: DuplicatesProgress | null }) {
  const share = progress && (progress.allBytes ? progress.bytes / progress.allBytes : progress.allFiles ? progress.files / progress.allFiles : null);
  if (share === null) return null;
  const percent = Math.min(Math.round(share * 100), 100);
  return (
    <span className="duplicates-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
      <span style={{ width: `${percent}%` }} />
    </span>
  );
}

interface GroupProps {
  group: Twins;
  kept: string;
  spared: ReadonlySet<string>;
  settings: DuplicateFilesProps['settings'];
  isOff: boolean;
  onKeep: (group: Twins, path: string) => void;
  onToggle: (path: string) => void;
  onFolder: (folder: string) => void;
  onShow: (entry: Entry) => void;
  onMenu: (at: Point, entry: Entry) => void;
}

/** Files with the same content: one that stays, and the others with a tick. */
const Group = memo(function Group({ group, kept, spared, settings, isOff, onKeep, onToggle, onFolder, onShow, onMenu }: GroupProps) {
  const { size, files } = group;
  const radio = useId();
  return (
    <fieldset className="duplicates-group" disabled={isOff}>
      <legend>
        <Badge name={files[0].name} isFolder={false} />
        <strong title={files[0].name}>{files.find(({ path }) => path === kept)?.name}</strong>
        <span>
          {plural(files.length, 'file')} of {formatSize(size, settings.sizes)}, {formatSize(freedBy(group), settings.sizes)} can be freed
        </span>
      </legend>
      {files.map((file) => {
        const entry = entryOf(file, size);
        const folder = folderOf(entry);
        const isKept = file.path === kept;
        return (
          <div
            key={file.path}
            className="duplicates-row"
            data-kept={isKept || undefined}
            onContextMenu={(event) => {
              event.preventDefault();
              onMenu({ x: event.clientX, y: event.clientY }, entry);
            }}
          >
            {/* The one that stays cannot be ticked, so never all of them go. */}
            <input type="checkbox" checked={!isKept && !spared.has(file.path)} disabled={isKept} aria-label={`Delete ${file.path}`} title={isKept ? 'This one stays' : 'Delete this copy'} onChange={() => onToggle(file.path)} />
            <label className="duplicates-keep" title="This one stays">
              <input type="radio" name={radio} checked={isKept} aria-label={`Keep ${file.path}`} onChange={() => onKeep(group, file.path)} />
              Keep
            </label>
            <span className="duplicates-name" title={file.path}>
              {file.name}
            </span>
            <button type="button" className="duplicates-folder" title={`${folder}\nClick to keep what is in this folder, in all groups`} onClick={() => onFolder(folder)}>
              {folder}
            </button>
            <span className="duplicates-date" title={file.created ? `Created: ${formatDate(file.created, 'long')}` : undefined}>
              {formatDate(file.modified, settings.dates)}
            </span>
            <button type="button" className="tool duplicates-show" title={file.hasOtherNames ? 'Show in the files. This file is in other places too (a hard link): to delete it here frees no room.' : 'Show in the files'} aria-label={`Show ${file.name} in the files`} onClick={() => onShow(entry)}>
              <FolderIcon size={15} />
            </button>
            {file.hasOtherNames && <span className="duplicates-note">Also in other places: frees no room</span>}
          </div>
        );
      })}
    </fieldset>
  );
});

/** Files with the same content below some folders, and a way to let go of the copies. It covers the window as `DiskUse` does. */
export function DuplicateFiles({ paths, settings, isMac, onGo, onTrash, onMenu, onClose }: DuplicateFilesProps) {
  const [least, setLeast] = useState(1024);
  /** `null` until it is known whether the user has to be asked. */
  const [isNetwork, setIsNetwork] = useState<boolean | null>(null);
  const [isAllowed, setIsAllowed] = useState(false);
  const [choice, setChoice] = useState<Choice>(FIRST_CHOICE);
  const [most, setMost] = useState(SHOWN);
  const [note, setNote] = useState('');
  const { found, progress, problem, isChecking, check, stopCheck, again, remove } = useDuplicates(paths, least, settings.searchesHidden || settings.showsHidden, isNetwork === false || isAllowed);
  const page = useRef<HTMLElement>(null);
  const isAsking = isNetwork === true && !isAllowed;
  useFullPage(page, found !== null || isAsking, onClose);
  const bin = isMac ? 'Trash' : 'Recycle Bin';

  useEffect(() => {
    let isCurrent = true;
    // Of a folder its own drive is asked for, also when it is the drive itself.
    api.safety(paths.map((path) => `${path.replace(/[\\/]$/, '')}${path.includes('\\') ? '\\' : '/'}file`)).then(
      (safety) => isCurrent && setIsNetwork(safety.isNetwork),
      () => isCurrent && setIsNetwork(true),
    );
    return () => {
      isCurrent = false;
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const groups = useMemo(() => found?.groups.slice(0, most) ?? [], [found, most]);
  const copies = useMemo(() => copiesOf(groups, choice), [groups, choice]);
  const freed = useMemo(() => found?.groups.reduce((sum, group) => sum + freedBy(group), 0) ?? 0, [found]);
  const look = () => {
    setNote('');
    setMost(SHOWN);
    setChoice((now) => ({ ...now, kept: FIRST_CHOICE.kept, spared: FIRST_CHOICE.spared }));
    again();
  };

  // ── What was deleted from here ───────────────────────────────────────────
  const trash = async () => {
    setNote('');
    const checked = await check(copies.sets);
    if (!checked) return;
    if (checked.other.length) setNote(`${plural(checked.other.length, 'file')} ${checked.other.length === 1 ? 'is' : 'are'} not the same any more and ${checked.other.length === 1 ? 'stays' : 'stay'}.`);
    if (checked.same.length) onTrash(checked.same);
  };
  useHeard<Job>('job', ({ kind, state }) => {
    if (!groups.length || (kind !== 'trash' && kind !== 'delete') || !(state === 'done' || state === 'failed' || state === 'cancelled')) return;
    // Some could perhaps not be deleted: only what is really gone goes from the list. It can also be deleted by its menu.
    duplicatesApi.goneFiles(groups.flatMap(({ files }) => files.map(({ path }) => path))).then(
      (gone) => gone.length && remove(gone),
      () => undefined, // then they stay in the list
    );
  });

  const act = useMemo(
    () => ({
      onKeep: (group: Twins, path: string) => setChoice((now) => keep(now, group, path)),
      onToggle: (path: string) => setChoice((now) => toggle(now, path)),
      onFolder: (folder: string) => setChoice((now) => withRule(now, 'folder', folder)),
    }),
    [],
  );
  const latest = useRef({ onGo, onMenu });
  latest.current = { onGo, onMenu };
  const go = useMemo(() => ({ onShow: (entry: Entry) => latest.current.onGo(folderOf(entry), entry.path), onMenu: (at: Point, entry: Entry) => latest.current.onMenu(at, entry) }), []);

  const leftOut = found
    ? [
        [found.online, 'only in the cloud'],
        [found.unread, 'not to be read'],
        [found.changed, 'changed in the meantime'],
      ]
        .filter(([count]) => count)
        .map(([count, why]) => `${count.toLocaleString('en-US')} ${why}`)
        .join(', ')
    : '';
  const places = [...new Set([...(paths.length > 1 ? paths : []), ...(choice.rule === 'folder' ? [choice.folder] : [])])];
  return (
    <section ref={page} className="usage duplicates" role="dialog" aria-modal="true" aria-label="Duplicate files" tabIndex={-1} data-own-keys="">
      <header className="usage-head">
        <h1>Duplicate files</h1>
        <span className="duplicates-places" title={paths.join('\n')}>
          in {paths.length === 1 ? paths[0] : plural(paths.length, 'folder')}
        </span>
        <label className="duplicates-select">
          Size
          <select value={least} disabled={isChecking} onChange={(event) => setLeast(Number(event.target.value))}>
            {LEAST.map(([bytes, label]) => (
              <option key={bytes} value={bytes}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <button type="button" className="tool" title="Look again" aria-label="Look again" disabled={isAsking || isChecking} onClick={look}>
          <RefreshIcon size={17} />
        </button>
        <button type="button" className="tool" title="Close (Esc)" aria-label="Close" onClick={onClose}>
          <CloseIcon />
        </button>
      </header>
      {found && groups.length > 0 ? (
        <>
          <div className="duplicates-tools">
            <label className="duplicates-select">
              Keep
              <select
                data-first
                value={choice.rule === 'folder' ? `in ${choice.folder}` : choice.rule}
                disabled={isChecking}
                onChange={({ target: { value } }) => setChoice((now) => (value.startsWith('in ') ? withRule(now, 'folder', value.slice(3)) : withRule(now, value as Rule)))}
              >
                {RULES.map(([rule, label]) => (
                  <option key={rule} value={rule}>
                    {label}
                  </option>
                ))}
                {places.map((folder) => (
                  <option key={folder} value={`in ${folder}`}>
                    The one in “{nameOf(folder)}”
                  </option>
                ))}
              </select>
            </label>
            <span className="duplicates-hint">The ticked copies go. A click on a folder keeps what is in there.</span>
            {isChecking ? (
              <>
                <Bar progress={progress} />
                <button type="button" className="button" onClick={stopCheck}>
                  Stop
                </button>
              </>
            ) : (
              <button type="button" className="button button-main" disabled={!copies.count} onClick={() => void trash()}>
                <TrashIcon size={15} /> Move {plural(copies.count, 'copy', 'copies')} to the {bin} ({formatSize(copies.bytes, settings.sizes)})
              </button>
            )}
          </div>
          <div className="duplicates-list">
            {groups.map((group) => (
              <Group key={keyOf(group)} group={group} kept={keptOf(group, choice)} spared={choice.spared} settings={settings} isOff={isChecking} {...act} {...go} />
            ))}
            {found.groups.length > groups.length && (
              <p className="duplicates-more">
                {plural(found.groups.length - groups.length, 'more group')} with less to free {found.groups.length - groups.length === 1 ? 'is' : 'are'} not shown, and {found.groups.length - groups.length === 1 ? 'stays as it is' : 'stay as they are'}.
                <button type="button" className="button" onClick={() => setMost((count) => count + SHOWN)}>
                  Show more
                </button>
              </p>
            )}
          </div>
        </>
      ) : (
        <div className="usage-wait">
          {isAsking ? (
            <>
              <strong>Look for duplicates on the network drive?</strong>
              <span className="duplicates-question">Files of the same size have to be read, which can take long and keeps the drive busy for others, too. Only two are read at a time, and you can stop it at any time.</span>
            </>
          ) : problem ? (
            <p role="alert">{problem}</p>
          ) : found ? (
            <strong>There are no duplicate files here.</strong>
          ) : (
            <>
              <span className="spinner" />
              <strong>{STEPS[progress?.step ?? 'looking']}…</strong>
              <span className="usage-so-far">{progress ? soFar(progress) : 'Looking at the first folders'}</span>
              <Bar progress={progress} />
              <span className="usage-current">{progress?.current}</span>
            </>
          )}
          <div className="duplicates-buttons">
            {isAsking && (
              <button type="button" className="button button-main" data-first onClick={() => setIsAllowed(true)}>
                Look for them
              </button>
            )}
            <button type="button" className="button" onClick={onClose}>
              {found || problem || isAsking ? 'Close' : 'Stop'}
            </button>
          </div>
        </div>
      )}
      <footer className="usage-foot" role="status">
        {isChecking && <span>{progress ? `${STEPS.checking}: ${soFar(progress)}` : `${STEPS.checking}…`}</span>}
        {found && !isChecking && (
          <span>
            {plural(found.groups.length, 'group')}
            {found.isCut && ' (the largest ones)'}, {formatSize(freed, settings.sizes)} can be freed. {plural(found.files, 'file')} compared in {formatMs(found.ms)}.
          </span>
        )}
        {leftOut && !isChecking && <span>Left out: {leftOut}.</span>}
        {note && <span className="usage-problem">{note}</span>}
        {found && problem && <span className="usage-problem">{problem}</span>}
      </footer>
    </section>
  );
}
