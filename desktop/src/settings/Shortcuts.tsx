import { useEffect, useState } from 'react';
import { CloseIcon, RefreshIcon, SearchIcon } from '../icons';
import type { ChangeSettings } from '../props';
import { keysFor, keysOf, shownKeys } from '../state/keys';
import type { Settings } from '../state/settings';
import { answerTo, findCommands, othersWith, withKeys, withoutKeys, withUsual, type Command } from './commandKeys';

interface ShortcutsProps {
  commands: readonly Command[];
  /** Those to show, when the search of the page found only some. */
  found?: readonly Command[];
  shortcuts: Settings['shortcuts'];
  isMac: boolean;
  onSettings: ChangeSettings;
}

const names = (commands: readonly Command[]) => commands.map(({ label }) => `“${label}”`).join(' and ');

/** All commands with their keys, which can be changed by pressing others. */
export function Shortcuts({ commands, found, shortcuts, isMac, onSettings }: ShortcutsProps) {
  const [words, setWords] = useState('');
  /** The command that waits for new keys. */
  const [waiting, setWaiting] = useState<Command | null>(null);
  /** Keys that were pressed for a command but belong to others. */
  const [wanted, setWanted] = useState<{ command: Command; keys: string } | null>(null);
  const [problem, setProblem] = useState('');
  const change = (to: Settings['shortcuts']) => {
    setWanted(null);
    onSettings({ shortcuts: to });
  };

  useEffect(() => {
    if (!waiting) return;
    const onKey = (event: KeyboardEvent) => {
      const answer = answerTo(event);
      if (answer === 'stop') {
        // Tab still goes on to the next button, but Escape must not close the page.
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopImmediatePropagation();
        }
        setWaiting(null);
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
      // The key that began the waiting can still be down.
      if (event.repeat || answer === 'wait') return;
      if (answer !== 'take') {
        setProblem(answer.problem);
        return;
      }
      const keys = keysOf(event, isMac);
      if (!keys) return;
      setWaiting(null);
      setProblem('');
      if (othersWith(keys, waiting, commands, shortcuts, isMac).length) setWanted({ command: waiting, keys });
      else onSettings({ shortcuts: withKeys(shortcuts, waiting, keys, isMac) });
    };
    const onElsewhere = (event: Event) => {
      const isHere = event.target instanceof Element && event.target.closest('[data-waiting]');
      if (!isHere) setWaiting(null);
    };
    window.addEventListener('keydown', onKey, true);
    window.addEventListener('pointerdown', onElsewhere, true);
    window.addEventListener('blur', onElsewhere);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      window.removeEventListener('pointerdown', onElsewhere, true);
      window.removeEventListener('blur', onElsewhere);
    };
  }, [waiting, commands, shortcuts, isMac, onSettings]);

  const shown = found ?? (words.trim() ? findCommands(words, commands, shortcuts, isMac) : commands);
  return (
    <div className="settings-page-shortcuts">
      {!found && (
        <div className="settings-page-field">
          <SearchIcon size={16} />
          <input type="text" value={words} placeholder="Find a command or keys" aria-label="Find a command or keys" spellCheck={false} onChange={(event) => setWords(event.target.value)} />
        </div>
      )}
      <table>
        <thead>
          <tr>
            <th scope="col">Command</th>
            <th scope="col">Keys</th>
            <th scope="col">
              <span className="settings-page-unseen">Change</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {shown.map((command) => {
            const keys = keysFor(command.id, shortcuts, isMac);
            const usual = keysFor(command.id, {}, isMac);
            const usualShown = usual.map((each) => shownKeys(each, isMac)).join(', ') || 'none';
            const isWaiting = waiting?.id === command.id;
            const asked = wanted?.command.id === command.id ? wanted.keys : null;
            const owners = asked ? othersWith(asked, command, commands, shortcuts, isMac) : [];
            const shared = keys.map((each) => ({ keys: each, others: othersWith(each, command, commands, shortcuts, isMac) })).filter(({ others }) => others.length);
            return (
              <tr key={command.id}>
                <th scope="row">
                  {command.label}
                  {isWaiting && problem && (
                    <p className="settings-page-clash" role="alert">
                      {problem}
                    </p>
                  )}
                  {asked && (
                    <p className="settings-page-clash" role="alert">
                      {shownKeys(asked, isMac)} belongs to {names(owners)}.
                      <button type="button" className="link" onClick={() => change(withKeys(withoutKeys(shortcuts, owners, asked, isMac), command, asked, isMac))}>
                        Use it here
                      </button>
                      <button type="button" className="link" onClick={() => setWanted(null)}>
                        Leave it there
                      </button>
                    </p>
                  )}
                  {!asked &&
                    shared.map((each) => (
                      <p key={each.keys} className="settings-page-clash">
                        {names(each.others)} has {shownKeys(each.keys, isMac)} too.
                        <button type="button" className="link" onClick={() => change(withoutKeys(shortcuts, each.others, each.keys, isMac))}>
                          Use it only here
                        </button>
                      </p>
                    ))}
                </th>
                <td>
                  <button
                    type="button"
                    className="settings-page-keys"
                    data-waiting={isWaiting || undefined}
                    aria-label={isWaiting ? `Press the new keys for ${command.label}` : `${command.label}: ${keys.map((each) => shownKeys(each, isMac)).join(', ') || 'no keys'}. Change`}
                    title={isWaiting ? undefined : 'Click, then press the new keys'}
                    onClick={() => {
                      setProblem('');
                      setWanted(null);
                      setWaiting(isWaiting ? null : command);
                    }}
                  >
                    {isWaiting ? 'Press the new keys…' : keys.length ? keys.map((each) => <kbd key={each}>{shownKeys(each, isMac)}</kbd>) : <span>None</span>}
                  </button>
                </td>
                <td>
                  <button type="button" className="tool" title="Remove the keys" aria-label={`Remove the keys of ${command.label}`} disabled={!keys.length} onClick={() => change(withKeys(shortcuts, command, '', isMac))}>
                    <CloseIcon size={14} />
                  </button>
                  <button
                    type="button"
                    className="tool"
                    title={`Back to the usual: ${usualShown}`}
                    aria-label={`${command.label}: back to the usual keys, ${usualShown}`}
                    disabled={shortcuts[command.id] === undefined}
                    onClick={() => change(withUsual(shortcuts, command))}
                  >
                    <RefreshIcon size={14} />
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {!shown.length && <p className="settings-page-none">No command has these words or keys.</p>}
    </div>
  );
}
