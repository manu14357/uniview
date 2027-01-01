import type { SettingsPageProps } from '../props';
import { keysFor, shownKeys } from '../state/keys';
import type { Settings } from '../state/settings';

/** Changing which keys a command has. The settings keep only what was changed: one shortcut, or an empty text for none. */

export type Command = SettingsPageProps['commands'][number];
type Changed = Settings['shortcuts'];

/** The other commands that have these keys. */
export const othersWith = (keys: string, command: Command, commands: readonly Command[], shortcuts: Changed, isMac: boolean) =>
  commands.filter(({ id }) => id !== command.id && keysFor(id, shortcuts, isMac).includes(keys));

/** Gives a command its usual keys again. */
export const withUsual = (shortcuts: Changed, command: Command): Changed => Object.fromEntries(Object.entries(shortcuts).filter(([id]) => id !== command.id));

/** Gives a command these keys in place of all it had; empty for none. */
export function withKeys(shortcuts: Changed, command: Command, keys: string, isMac: boolean): Changed {
  const others = withUsual(shortcuts, command);
  const isUsual = keysFor(command.id, {}, isMac).join(' ') === keys;
  return isUsual ? others : { ...others, [command.id]: keys };
}

/** Takes these keys away from commands. One that has others too keeps the first of them. */
export function withoutKeys(shortcuts: Changed, commands: readonly Command[], keys: string, isMac: boolean): Changed {
  return commands.reduce((now, command) => withKeys(now, command, keysFor(command.id, now, isMac).find((other) => other !== keys) ?? '', isMac), shortcuts);
}

/** The commands with all of these words in their names, or with these keys, as they are written or as they are shown. */
export function findCommands(words: string, commands: readonly Command[], shortcuts: Changed, isMac: boolean): Command[] {
  const text = words.trim().toLowerCase();
  const wanted = text.split(/\s+/);
  return commands.filter((command) => {
    const label = command.label.toLowerCase();
    if (wanted.every((word) => label.includes(word))) return true;
    return keysFor(command.id, shortcuts, isMac).some((keys) => keys.toLowerCase().includes(text) || shownKeys(keys, isMac).toLowerCase().includes(text));
  });
}

/** What a pressed key means while new keys are waited for; a text says why these cannot be used. */
export function answerTo({ key, ctrlKey, altKey, metaKey }: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'altKey' | 'metaKey'>): 'wait' | 'stop' | 'take' | { problem: string } {
  const hasMain = ctrlKey || altKey || metaKey;
  if (['Control', 'Shift', 'Alt', 'AltGraph', 'Meta', 'CapsLock', 'Process', 'Unidentified'].includes(key)) return 'wait';
  if (!hasMain && (key === 'Escape' || key === 'Tab')) return 'stop';
  // Letters go to the file whose name begins with them.
  if (!hasMain && (key === 'Dead' || (key.length === 1 && key !== ' '))) return { problem: 'A letter alone finds a file by its name. Press it together with other keys.' };
  return 'take';
}
