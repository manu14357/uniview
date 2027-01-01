import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { api } from './api';
import { Ask, AskName, RenameMany } from './around/dialogs';
import type { Entry } from './entry';
import { isPackName } from './kinds';
import { folderOf } from './paths';
import type { AskProps, ChangeSettings } from './props';
import { plural } from './state/formats';
import { freeName } from './state/names';
import type { Settings } from './state/settings';
import { useHistory } from './state/useHistory';
import { useJobs } from './state/useJobs';
import type { Job, JobKind, Listing } from './types';

export interface Toast {
  text: string;
  /** What the user can do about it. */
  action?: [label: string, run: () => void];
}

interface Copied {
  paths: string[];
  isCut: boolean;
}

interface WorkProps {
  settings: Settings;
  onSettings: ChangeSettings;
  isMac: boolean;
  onToast: (toast: Toast) => void;
  onProblem: (cause: unknown) => void;
  /** These are new in a folder, to select them there. */
  onMade: (folder: string, paths: string[]) => void;
  /** Folders are to be read again. */
  onChanged: () => void;
}

/** A shorter job is over before anyone could look at it. */
const SHOWN_MS = 500;
const DONE: Record<JobKind, string> = { copy: 'Copied', move: 'Moved', trash: 'Deleted', delete: 'Deleted forever', extract: 'Unpacked', pack: 'Packed' };

const nameOf = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;
const folderOfPath = (path: string) => folderOf({ path, name: nameOf(path), isFolder: false, size: 0, modified: 0 });
const isSame = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** All that changes files, with the questions before it and the words after it. */
export function useWork({ settings, onSettings, isMac, onToast, onProblem, onMade, onChanged }: WorkProps) {
  const [dialog, setDialog] = useState<ReactNode>(null);
  const [copied, setCopied] = useState<Copied | null>(null);
  const history = useHistory();
  const bin = isMac ? 'Trash' : 'Recycle Bin';
  const current = useRef({ settings, onToast, onMade, onChanged });
  current.current = { settings, onToast, onMade, onChanged };

  const undo = useCallback(
    () =>
      api.undo().then(
        (paths) => void (paths.length && current.current.onMade(folderOfPath(paths[0]), paths)),
        (cause) => {
          // Most of it may have been done.
          onProblem(cause);
          current.current.onChanged();
        },
      ),
    [onProblem],
  );
  const redo = useCallback(
    () =>
      api.redo().then(
        (paths) => void (paths.length && current.current.onMade(folderOfPath(paths[0]), paths)),
        (cause) => {
          // Most of it may have been done.
          onProblem(cause);
          current.current.onChanged();
        },
      ),
    [onProblem],
  );
  const { jobs, start, control, answer, forget } = useJobs(
    useCallback(
      (job: Job) => {
        const { settings: now, onToast: tell, onMade: made } = current.current;
        if (job.made.length && job.state !== 'cancelled' && now.selectsNew && job.kind !== 'trash' && job.kind !== 'delete') made(job.place, job.made);
        // Another window of the app hears of it, too: the one in use tells it.
        if (!document.hasFocus()) return;
        // The panel tells of the longer ones, and of all that went wrong.
        if (job.state === 'failed' && !now.showsJobs) tell({ text: job.problems[0]?.reason ?? 'It could not be done.' });
        if (job.state !== 'done' || job.problems.length || (now.showsJobs && job.ms >= SHOWN_MS && job.kind !== 'trash')) return;
        const files = plural(Math.max(job.files, job.made.length, 1), 'item');
        tell({ text: job.kind === 'trash' ? `${files} moved to the ${bin}.` : `${DONE[job.kind]} ${files} in ${Math.max(1, Math.round(job.ms)).toLocaleString()} ms.`, action: job.kind === 'delete' ? undefined : ['Undo', () => void undo()] });
      },
      [bin, undo],
    ),
  );

  /** What is on the clipboard may come from another program. */
  const look = useCallback(() => void api.copiedFiles().then(setCopied, () => setCopied(null)), []);
  useEffect(() => {
    look();
    window.addEventListener('focus', look);
    return () => window.removeEventListener('focus', look);
  }, [look]);

  const ask = useCallback(
    (question: Omit<AskProps, 'onDone'>) =>
      new Promise<{ isConfirmed: boolean; isTicked: boolean }>((resolve) =>
        setDialog(
          <Ask
            {...question}
            onDone={(isConfirmed, isTicked) => {
              setDialog(null);
              resolve({ isConfirmed, isTicked });
            }}
          />,
        ),
      ),
    [],
  );
  const run = useCallback((kind: JobKind, sources: string[], target?: string, conflict = current.current.settings.conflict) => start({ kind, sources, target, conflict, verify: current.current.settings.verifies }).catch(onProblem), [start, onProblem]);

  const erase = useCallback(
    async (paths: string[], reason = '') => {
      if (!paths.length) return;
      const { isConfirmed } = await ask({
        title: paths.length === 1 ? 'Delete this forever?' : `Delete ${plural(paths.length, 'item')} forever?`,
        text: `${reason ? `${reason} ` : ''}This cannot be undone.`,
        names: paths.map(nameOf),
        confirm: 'Delete forever',
        isDanger: true,
      });
      if (isConfirmed) await run('delete', paths);
    },
    [ask, run],
  );
  const trash = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      try {
        const { hasBin } = await api.safety(paths);
        if (!hasBin) return await erase(paths, `There is no ${bin} on this drive.`);
        if (current.current.settings.asksBeforeTrash) {
          const { isConfirmed, isTicked } = await ask({ title: `Move ${plural(paths.length, 'item')} to the ${bin}?`, text: 'You can take them back from there.', names: paths.map(nameOf), confirm: 'Delete', option: 'Do not ask again' });
          if (isTicked) onSettings({ asksBeforeTrash: false });
          if (!isConfirmed) return;
        }
        await run('trash', paths);
      } catch (cause) {
        onProblem(cause);
      }
    },
    [ask, erase, run, bin, onSettings, onProblem],
  );

  /** Copies or moves files into a folder. */
  const put = useCallback(
    async (paths: string[], target: string, isMove: boolean) => {
      const sources = isMove ? paths.filter((path) => !isSame(folderOfPath(path), target)) : paths;
      if (!sources.length) return false;
      if (isMove && current.current.settings.asksOnNetwork) {
        const { isNetwork } = await api.safety(sources).catch(() => ({ isNetwork: true }));
        if (isNetwork) {
          const { isConfirmed, isTicked } = await ask({
            title: `Move ${plural(sources.length, 'item')} on the network drive?`,
            text: `They go to “${nameOf(target)}”, and others who use the drive do not find them in the old place any more.`,
            names: sources.map(nameOf),
            confirm: 'Move',
            option: 'Do not ask again',
          });
          if (isTicked && isConfirmed) onSettings({ asksOnNetwork: false });
          if (!isConfirmed) return false;
        }
      }
      await run(isMove ? 'move' : 'copy', sources, target);
      return true;
    },
    [ask, run, onSettings],
  );

  const copy = useCallback(
    (paths: string[], isCut: boolean) =>
      void api.copyFiles(paths, isCut).then(() => {
        setCopied({ paths, isCut });
        current.current.onToast({ text: `${plural(paths.length, 'item')} ${isCut ? 'cut' : 'copied'}. Go to a folder and paste.` });
      }, onProblem),
    [onProblem],
  );
  const paste = useCallback(
    async (target: string) => {
      try {
        const files = await api.copiedFiles();
        setCopied(files);
        if (!files?.paths.length) return;
        const isPut = await put(files.paths, target, files.isCut);
        // What was cut can only be pasted once.
        if (isPut && files.isCut) {
          await api.copyFiles([], false);
          setCopied(null);
        }
      } catch (cause) {
        onProblem(cause);
      }
    },
    [put, onProblem],
  );

  const askName = useCallback(
    (question: { title: string; label: string; first: string; confirm: string; taken: readonly string[] }) =>
      new Promise<string | null>((resolve) =>
        setDialog(
          <AskName
            {...question}
            onDone={(name) => {
              setDialog(null);
              resolve(name);
            }}
          />,
        ),
      ),
    [],
  );
  /** Makes a folder or a file with a name that is free, and gives its path. */
  const make = useCallback(
    async (folder: Listing, isFolder: boolean) => {
      const taken = folder.entries.map(({ name }) => name);
      try {
        return isFolder ? await api.newFolder(folder.path, freeName('New folder', taken)) : await api.newFile(folder.path, freeName('New text.txt', taken));
      } catch (cause) {
        onProblem(cause);
        return null;
      }
    },
    [onProblem],
  );
  const rename = useCallback((entry: Entry, name: string) => void api.rename(entry.path, name).then((path) => current.current.onMade(folderOfPath(path), [path]), onProblem), [onProblem]);
  const renameMany = useCallback(
    (entries: Entry[], taken: readonly string[]) =>
      setDialog(
        <RenameMany
          entries={entries}
          taken={taken}
          onDone={(names) => {
            setDialog(null);
            if (names?.length) {
              const started = performance.now();
              void api.renameMany(names).then((paths) => {
                if (paths.length) current.current.onMade(folderOfPath(paths[0]), paths);
                current.current.onToast({ text: `${plural(names.length, 'name')} changed in ${Math.max(1, Math.round(performance.now() - started)).toLocaleString()} ms.`, action: ['Undo', () => void undo()] });
              }, onProblem);
            }
          }}
        />,
      ),
    [onProblem, undo],
  );
  const pack = useCallback(
    async (entries: Entry[], folder: Listing) => {
      const taken = folder.entries.map(({ name }) => name);
      const first = entries.length === 1 ? entries[0].name.replace(/(?<=.)\.[^.]+$/, entries[0].isFolder ? '$&' : '') : nameOf(folder.path).replace(/[:\\/]/g, '') || 'Files';
      const name = await askName({ title: `Pack ${plural(entries.length, 'item')} into an archive`, label: 'Name, ending in .zip or .tar.gz', first: freeName(`${first}.zip`, taken), confirm: 'Pack', taken });
      if (!name) return;
      const separator = folder.path.includes('\\') ? '\\' : '/';
      const target = `${folder.path.replace(/[\\/]$/, '')}${separator}${isPackName(name) ? name : `${name}.zip`}`;
      await run(
        'pack',
        entries.map(({ path }) => path),
        target,
      );
    },
    [askName, run],
  );

  const shownJobs = useMemo(() => jobs.filter((job) => job.question || job.problems.length || (settings.showsJobs && job.ms >= SHOWN_MS)), [jobs, settings.showsJobs]);
  const cut = useMemo(() => new Set(copied?.isCut ? copied.paths : []), [copied]);
  return { jobs: shownJobs, control, answer, forget, history, undo, redo, copied, cut, dialog, trash, erase, put, run, copy, paste, make, rename, renameMany, pack };
}
