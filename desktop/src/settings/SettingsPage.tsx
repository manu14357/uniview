import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { listen } from '@tauri-apps/api/event';
import { clearModelCache } from '../../../src';
import { downloadBlob } from '../../../src/utils/download';
import { api, type Association, type KnownParts } from '../api';
import { CloseIcon, ExternalIcon, SearchIcon } from '../icons';
import { clearPictures } from '../keptPictures';
import type { SettingsPageProps } from '../props';
import { DEFAULTS, type Settings } from '../state/settings';
import { findCommands } from './commandKeys';
import { findApi } from '../find/api';
import { useFindState } from '../find/useFind';
import { useSystemLines } from '../everywhere/useSystemLines';
import { Choice, ColourField, ColumnsField, FolderField, NumberField, OnceButton, Row, Switch } from './fields';
import { findSettings, inWordsOf, isUsual, LINES, readSettings, SECTIONS, settingsFile, usualOf, type Line, type OwnId, type SectionId } from './list';
import { Shortcuts } from './Shortcuts';
import { SpeedTest, useSpeed } from './SpeedTest';
import { keptRules, takeRules } from '../tidy/useRules';
import './settings.css';

declare const __UNIVIEW_VERSION__: string;

const GITHUB = 'https://github.com/manu14357/uniview';
const LINKS: readonly [label: string, address: string][] = [
  ['Source', GITHUB],
  ['What is new', `${GITHUB}/releases`],
  ['Report a problem', `${GITHUB}/issues`],
];
/** Settings are a few thousand letters. */
const MOST_IN_FILE = 1_000_000;

/** What the window tells in the page itself, which covers all messages behind it. */
interface Note {
  text: string;
  isProblem?: boolean;
  /** The settings before, to take a large change back. */
  before?: Settings;
}

/** What the page shows for a line that is not just one value. */
interface Own {
  text?: ReactNode;
  control?: ReactNode;
  below?: ReactNode;
}

const changeOf = (id: keyof Settings, value: unknown) => ({ [id]: value }) as unknown as Partial<Settings>;

/** All that can be set, in sections at the left and with one search for everything. */
export function SettingsPage({ settings, onSettings, isMac, version, commands, hasRecent, onForgetRecent, onForgetViews, onCheck, onPickFolder, onProblem, onClose }: SettingsPageProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const file = useRef<HTMLInputElement>(null);
  const [section, setSection] = useState<SectionId>('appearance');
  const [words, setWords] = useState('');
  const [note, setNote] = useState<Note | null>(null);
  const [association, setAssociation] = useState<Association | null>(null);
  const [known, setKnown] = useState<KnownParts | null>(null);
  const [checked, setChecked] = useState('');
  const fail = useCallback(
    (cause: unknown) => {
      setNote({ text: String(cause), isProblem: true });
      onProblem(String(cause));
    },
    [onProblem],
  );
  const speed = useSpeed(fail);

  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    search.current?.focus();
    api.association().then(setAssociation, () => undefined);
    api.knownParts().then(setKnown, () => undefined);
    const heard = listen<string | null>('exported', ({ payload }) =>
      setNote(payload ? { text: `Saved in your downloads as “${payload.split(/[\\/]/).pop()}”.` } : { text: 'The file could not be saved. Check that there is room in your folder for downloads.', isProblem: true }),
    );
    return () => void heard.then((stop) => stop());
  }, []);

  const names = useFindState();
  const system = useSystemLines(isMac, fail);

  const associate = (isOn: boolean) => void api.setAssociation(isOn).then(setAssociation, fail);
  const lookForUpdate = () => {
    setChecked('Looking…');
    onCheck().then(
      (isNewer) => (isNewer ? dialog.current?.close() : setChecked('This is the newest version.')),
      () => setChecked('The newest version could not be looked up. Check your connection.'),
    );
  };
  const pickFolder = (line: Extract<Line, { kind: 'folder' }>) => void onPickFolder().then((folder) => folder && set({ ...line.chooses, ...changeOf(line.id, folder) }), fail);
  /** One small change. Taking back a large one from before would undo this too, so that is no longer offered. */
  const set = useCallback(
    (to: Partial<Settings>) => {
      setNote((now) => (now?.before ? null : now));
      onSettings(to);
    },
    [onSettings],
  );
  const change = (to: Partial<Settings>, text: string) => {
    setNote({ text, before: settings });
    onSettings(to);
  };
  const load = async (chosen: File) => {
    const text = chosen.size > MOST_IN_FILE ? '' : await chosen.text();
    const read = readSettings(text);
    const folders = read ? takeRules(text) : 0;
    if (read) change(read, `The settings from “${chosen.name}” are used now${folders ? `, and its rules for ${folders === 1 ? 'a folder' : `${folders} folders`}` : ''}.`);
    else fail(`“${chosen.name}” is not a file with settings of UniView. Choose one that was saved here.`);
  };

  const isSearching = words.trim() !== '';
  const lines = (isSearching ? findSettings(words) : LINES.filter((line) => line.section === section)).filter(({ id }) => (id !== 'usual-program' || association === 'on') && (id !== 'win-e' || !isMac));
  const hasShortcuts = lines.some(({ id }) => id === 'shortcuts');
  const foundCommands = isSearching && !hasShortcuts ? findCommands(words, commands, settings.shortcuts, isMac) : undefined;
  const shown = foundCommands?.length ? [...lines, ...LINES.filter(({ id }) => id === 'shortcuts')] : lines;

  const own: Record<OwnId, Own> = {
    ...system,
    shortcuts: { below: <Shortcuts commands={commands} found={foundCommands} shortcuts={settings.shortcuts} isMac={isMac} onSettings={set} /> },
    'speed-test': { below: <SpeedTest speed={speed} about={`UniView ${version} on ${isMac ? 'macOS' : 'Windows'}`} onProblem={fail} /> },
    'folder-views': { control: <OnceButton label="Forget" done="Forgotten" run={onForgetViews} onProblem={fail} /> },
    'open-with':
      association === 'bySystem'
        ? { text: 'Right-click a file in the Finder and choose Open With. “Get Info” there also makes UniView the usual app for a kind of file.' }
        : { control: <Switch label="Open with UniView" value={association === 'on'} isOff={!association} onChange={associate} /> },
    'usual-program': {
      control: (
        <button type="button" className="button" onClick={() => void api.defaultApps().catch(fail)}>
          Choose…
        </button>
      ),
    },
    'known-parts': {
      text: known?.files ? `Parts are taken from the paths in the assembly. From your search for missing ones, the names and places of ${known.files.toLocaleString('en')} CAD files on ${known.drives.join(', ')} are kept.` : undefined,
      control: <OnceButton label="Forget" done="Forgotten" isOff={!known?.files} run={() => api.forgetParts().then(() => setKnown(null))} onProblem={fail} />,
    },
    'all-names': {
      text: names?.isOn ? `${names.names.toLocaleString('en')} names of files on the built-in disks are kept on this computer, so that a search over all of them takes milliseconds.${names.isWalking ? ' The disks are being read.' : ''}` : undefined,
      control: (
        <div className="settings-page-buttons">
          {names?.isOn && (
            <button type="button" className="button" disabled={names.isWalking} onClick={() => void findApi.again().catch(fail)}>
              Read again
            </button>
          )}
          <Switch label="Find files on this computer at once" value={names?.isOn ?? false} isOff={!names} onChange={(isOn) => void findApi.set(isOn).catch(fail)} />
        </div>
      ),
    },
    'kept-models': { control: <OnceButton label="Clear" done="Cleared" run={() => Promise.all([clearModelCache(), clearPictures()])} onProblem={fail} /> },
    'recent-files': {
      control: (
        <button type="button" className="button" disabled={!hasRecent} onClick={onForgetRecent}>
          Forget
        </button>
      ),
    },
    'settings-file': {
      control: (
        <div className="settings-page-buttons">
          <button type="button" className="button" onClick={() => downloadBlob(new Blob([settingsFile(settings, keptRules())], { type: 'application/json' }), 'UniView settings.json')}>
            Save
          </button>
          <button type="button" className="button" onClick={() => file.current?.click()}>
            Open…
          </button>
          <input
            ref={file}
            type="file"
            accept=".json,application/json"
            hidden
            onChange={(event) => {
              const chosen = event.target.files?.[0];
              event.target.value = ''; // the same file can be chosen again
              if (chosen) load(chosen).catch(() => fail(`“${chosen.name}” could not be read.`));
            }}
          />
        </div>
      ),
    },
    'all-usual': {
      control: (
        <button type="button" className="button" onClick={() => change(DEFAULTS, 'All settings are back to the usual.')}>
          Back to the usual settings
        </button>
      ),
    },
    updates: {
      text: checked || undefined,
      control: (
        <div className="settings-page-buttons">
          <span>{version}</span>
          <button type="button" className="button" disabled={checked === 'Looking…'} onClick={lookForUpdate}>
            Look for updates
          </button>
        </div>
      ),
    },
    links: {
      below: (
        <>
          <div className="settings-page-buttons">
            {LINKS.map(([label, address]) => (
              <a key={address} className="link settings-page-link" href={address} target="_blank" rel="noreferrer">
                {label} <ExternalIcon size={14} />
              </a>
            ))}
          </div>
          <p>
            UniView {version} · viewer {__UNIVIEW_VERSION__} · MIT licence. Your files stay where they are: UniView changes, moves or deletes them only when you tell it to, and never sends them anywhere by itself.
          </p>
        </>
      ),
    },
  };

  const show = (line: Line) => {
    const label = inWordsOf(line.label, isMac);
    const text = inWordsOf(line.text, isMac);
    const isOff = line.needs !== undefined && !settings[line.needs];
    const row = (control: ReactNode) => (
      <Row key={line.id} label={label} text={text} isOff={isOff}>
        {control}
      </Row>
    );
    const field = { label, isOff };
    switch (line.kind) {
      case 'switch':
        return row(<Switch {...field} value={settings[line.id]} onChange={(value) => set(changeOf(line.id, value))} />);
      case 'choice':
        return row(<Choice {...field} options={line.options} value={settings[line.id]} onChange={(value) => set(changeOf(line.id, value))} />);
      case 'number':
        return row(<NumberField {...field} least={line.least} most={line.most} step={line.step} unit={line.unit} value={settings[line.id]} onChange={(value) => set(changeOf(line.id, value))} />);
      case 'folder':
        return row(<FolderField {...field} value={settings[line.id]} onPick={() => pickFolder(line)} />);
      case 'colour':
        return row(<ColourField {...field} value={settings.accent} onChange={(accent) => set({ accent })} />);
      case 'columns':
        return row(<ColumnsField {...field} value={settings.columns} onChange={(columns) => set({ columns })} />);
      case 'own': {
        const { text: ownText, control, below } = own[line.id];
        return (
          <Row key={line.id} label={label} text={ownText ?? text} below={below}>
            {control}
          </Row>
        );
      }
    }
  };

  const groups = SECTIONS.map((each) => ({ ...each, lines: shown.filter((line) => line.section === each.id) })).filter((each) => each.lines.length);
  return (
    <dialog ref={dialog} className="settings-page" aria-label="Settings" onClose={onClose}>
      <div className="settings-page-frame">
        <header>
          <h1>Settings</h1>
          <div className="settings-page-field">
            <SearchIcon size={16} />
            <input
              ref={search}
              type="text"
              value={words}
              placeholder="Find a setting"
              aria-label="Find a setting"
              spellCheck={false}
              onChange={(event) => setWords(event.target.value)}
              onKeyDown={(event) => {
                // Escape ends the search first, and closes the page after that.
                if (event.key !== 'Escape' || !words) return;
                event.preventDefault();
                event.stopPropagation();
                setWords('');
              }}
            />
            {words && (
              <button type="button" title="End the search" aria-label="End the search" onClick={() => setWords('')}>
                <CloseIcon size={14} />
              </button>
            )}
          </div>
          <button type="button" className="tool" title="Close (Esc)" aria-label="Close the settings" onClick={() => dialog.current?.close()}>
            <CloseIcon />
          </button>
        </header>
        <nav aria-label="Sections of the settings">
          {SECTIONS.map(({ id, label }) => (
            <button
              key={id}
              type="button"
              aria-current={!isSearching && id === section ? 'page' : undefined}
              onClick={() => {
                setWords('');
                setSection(id);
              }}
            >
              {label}
            </button>
          ))}
        </nav>
        {/* Another section begins at its top. */}
        <main key={isSearching ? 'found' : section}>
          <div className="settings-page-lines">
            {groups.map(({ id, label, lines: all }) => (
              <section key={id} aria-label={label}>
                <div className="settings-page-head">
                  <h2>{label}</h2>
                  {!isSearching && Object.keys(usualOf(id)).length > 0 && (
                    <button type="button" className="link" disabled={isUsual(id, settings)} onClick={() => change(usualOf(id), `“${label}” is back to the usual settings.`)}>
                      Back to the usual settings
                    </button>
                  )}
                </div>
                {all.map(show)}
              </section>
            ))}
            {!groups.length && <p className="settings-page-none">No setting has these words. Try another one, such as “colour” or “tabs”.</p>}
          </div>
        </main>
        {note && (
          <div className="settings-page-note" role={note.isProblem ? 'alert' : 'status'} data-problem={note.isProblem || undefined}>
            <span>{note.text}</span>
            {note.before && (
              <button
                type="button"
                className="link"
                onClick={() => {
                  onSettings(note.before!);
                  setNote(null);
                }}
              >
                Take it back
              </button>
            )}
            <button type="button" className="tool" title="Close" aria-label="Close the message" onClick={() => setNote(null)}>
              <CloseIcon size={14} />
            </button>
          </div>
        )}
      </div>
    </dialog>
  );
}
