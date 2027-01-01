import type { Action } from '../types';
import { scoreOf } from './score';

/** A line of the palette: a command, or a place to go to. */
export interface Choice {
  id: string;
  label: string;
  /** Beside the label: where a place is. */
  about?: string;
  action?: Action;
  path?: string;
}

export interface Hit {
  choice: Choice;
  /** The letters that were found, in the label and in the text beside it. */
  marks: number[];
  aboutMarks: number[];
}

const MOST_USED = 8;
const MOST_HITS = 200;

/** Commands with their submenus laid out flat, and places. */
export function choicesOf(actions: readonly Action[], places: readonly { name: string; path: string }[]): Choice[] {
  const all = new Map<string, Choice>();
  const add = (action: Action, before: string) => {
    const label = before + action.label;
    if (action.more) action.more.forEach((inner) => add(inner, `${label} › `));
    else if (!all.has(action.id)) all.set(action.id, { id: action.id, label, action });
  };
  actions.forEach((action) => add(action, ''));
  for (const { name, path } of places) {
    const id = `place:${path}`;
    if (!all.has(id)) all.set(id, { id, label: name, about: path, path });
  }
  return [...all.values()];
}

/** What fits to the words, the best first. Without words those that were used last, and then all. */
export function findChoices(choices: readonly Choice[], words: string, used: readonly string[]): { hits: Hit[]; recent: number } {
  if (!words.trim()) {
    const byId = new Map(choices.map((choice) => [choice.id, choice]));
    const last = used.flatMap((id) => byId.get(id) ?? []);
    const rest = choices.filter(({ id }) => !used.includes(id));
    return { hits: [...last, ...rest].map((choice) => ({ choice, marks: [], aboutMarks: [] })), recent: last.length };
  }
  const typed = words.trim().replace(/^"|"$/g, '');
  const found: (Hit & { score: number })[] = [];
  // Such as `C:\Work`, `\\server\share` or `/Users`.
  if (/^([a-z]:([\\/]|$)|\\\\|\/)/i.test(typed)) found.push({ choice: { id: `place:${typed}`, label: `Go to ${typed}`, path: typed }, marks: [], aboutMarks: [], score: Infinity });
  for (const choice of choices) {
    // It is the first one already.
    if (found[0]?.choice.id === choice.id) continue;
    const own = scoreOf(words, choice.label);
    const beside = own || !choice.about ? null : scoreOf(words, choice.about);
    if (!own && !beside) continue;
    // What cannot be done now comes last, and so does what only fits by its path.
    const score = (own?.score ?? beside!.score / 2) + (used.includes(choice.id) ? 2 : 0) - (choice.action?.isOff ? 1000 : 0);
    found.push({ choice, marks: own?.at ?? [], aboutMarks: beside?.at ?? [], score });
  }
  return { hits: found.sort((a, b) => b.score - a.score).slice(0, MOST_HITS), recent: 0 };
}

export const usedNext = (used: readonly string[], id: string): string[] => [id, ...used.filter((other) => other !== id)].slice(0, MOST_USED);
