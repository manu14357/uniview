import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { api, type Start } from '../api';
import type { Entry } from '../entry';
import { FindEverywhere } from '../find/FindEverywhere';
import { followed } from '../icon/follow';
import { canShow, isArchive } from '../kinds';
import { useHeard } from '../state/useHeard';
import { useSettings } from '../useSettings';
import { finderApi } from './api';
import { keepUsed, readUsed, withUse } from './often';
import { arrangeFound, isProgramFile, programName } from './programs';
import './everywhere.css';

/** The label of the window in src-tauri/src/finder.rs. */
export const FINDER = 'finder';

/** The search in a small window of its own, over all other programs. The window is hidden and not closed, so this stays. */
export function Finder({ start }: { start: Start }) {
  const { settings } = useSettings();
  const [programs, setPrograms] = useState<readonly Entry[]>([]);
  const [used, setUsed] = useState(readUsed);
  const [problem, setProblem] = useState('');
  const [turn, setTurn] = useState(0);
  const typed = useRef('');

  useLayoutEffect(() => void (document.documentElement.dataset.window = FINDER), []);
  const readPrograms = useCallback(() => void finderApi.programs().then(setPrograms, () => undefined), []);
  useEffect(readPrograms, [readPrograms]);
  useHeard('finder-shown', () => {
    // Programs come and go.
    readPrograms();
    const field = document.querySelector<HTMLInputElement>('.find input');
    field?.focus();
    field?.select();
  });

  const menu = useMemo(() => new Set(programs.map(({ path }) => path)), [programs]);
  const isProgram = useCallback((entry: Entry) => menu.has(entry.path) || isProgramFile(entry), [menu]);
  const arrange = useCallback(
    (text: string, found: readonly Entry[]) => {
      typed.current = text;
      return arrangeFound(text, found, programs, used);
    },
    [programs, used],
  );
  const inWords = useCallback((entry: Entry) => (isProgram(entry) ? { name: programName(entry), place: menu.has(entry.path) ? 'Program' : undefined } : {}), [isProgram, menu]);

  const close = () => {
    setProblem('');
    void finderApi.hide().catch(() => undefined);
    // Ready for the next time: a hidden window is not drawn anew when it is shown.
    setTurn((now) => now + 1);
  };
  /** The window is gone already, and comes back to say it. */
  const fail = (cause: unknown) => {
    setProblem(String(cause));
    void finderApi.show().catch(() => undefined);
  };
  const note = (entry: Entry) => {
    const next = withUse(readUsed(), entry, menu.has(entry.path), typed.current, Date.now());
    keepUsed(next);
    setUsed(next);
  };
  const open = async (entry: Entry) => {
    if (isProgram(entry)) return api.openElsewhere(entry.path);
    // A shortcut to a folder or a drawing leads there.
    const [target] = await followed([entry], settings.opensInViewer);
    const isHere = target.isFolder || isArchive(target.name) || (settings.opensInViewer && canShow(target.name));
    return isHere ? finderApi.open(target.path, false) : api.openElsewhere(target.path);
  };

  return (
    <FindEverywhere
      key={turn}
      label={start.isMac ? 'Find an app, a file or a folder' : 'Find a program, a file or a folder'}
      arrange={arrange}
      inWords={inWords}
      note={problem}
      onOpen={(entry) => {
        note(entry);
        open(entry).catch(fail);
      }}
      onShow={(entry) => {
        note(entry);
        finderApi.open(entry.path, true).catch(fail);
      }}
      onClose={close}
      onProblem={fail}
    />
  );
}
