export interface Found {
  score: number;
  /** Which letters of the label were found, in order. */
  at: number[];
}

const FIRST = 12;
const START_OF_WORD = 9;
/** As much as another start: a word that is typed as it is comes before one made of first letters. */
const NEXT = 9;
const MOST_LETTERS = 200;

/** How well the letter at this place says what the label is about. */
function worth(letters: string[], at: number): number {
  if (at === 0) return FIRST;
  const isStart = /[\s\\/._\-:(›]/.test(letters[at - 1]) || (/\p{Lu}/u.test(letters[at]) && /\p{Ll}/u.test(letters[at - 1]));
  return isStart ? START_OF_WORD : 1;
}

/**
 * Looks for the letters of `words` in a label, in their order but not
 * necessarily side by side: `cpa` finds `Copy path`. Letters at the start of
 * words and side by side count more. `null` if they are not all there.
 */
export function scoreOf(words: string, label: string): Found | null {
  const wanted = Array.from(words.toLowerCase()).filter((letter) => letter.trim());
  const letters = Array.from(label).slice(0, MOST_LETTERS);
  if (!wanted.length) return { score: 0, at: [] };
  const small = letters.map((letter) => letter.toLowerCase());
  const values = letters.map((_, at) => worth(letters, at));
  // The best score with the wanted letters so far, the last of them at each place, and where the one before it was.
  let best: number[] = [];
  const from: number[][] = [];
  for (const [row, letter] of wanted.entries()) {
    const next = new Array<number>(letters.length).fill(-Infinity);
    const before = new Array<number>(letters.length).fill(-1);
    let most = -Infinity;
    let mostAt = -1;
    for (let at = 0; at < letters.length; at++) {
      if (row > 0 && at > 1 && best[at - 2] > most) {
        most = best[at - 2];
        mostAt = at - 2;
      }
      if (small[at] !== letter) continue;
      if (row === 0) {
        next[at] = values[at];
        continue;
      }
      const beside = at > 0 ? best[at - 1] + NEXT : -Infinity;
      const apart = most - 1;
      next[at] = values[at] + Math.max(beside, apart);
      before[at] = beside >= apart ? at - 1 : mostAt;
    }
    best = next;
    from.push(before);
  }
  let end = 0;
  for (let at = 1; at < best.length; at++) if (best[at] > best[end]) end = at;
  if (!(best[end] > -Infinity)) return null;
  const at = [end];
  for (let row = wanted.length - 1; row > 0; row--) at.unshift(from[row][at[0]]);
  // Of two that fit as well, the shorter one.
  return { score: best[end] - letters.length / 100, at };
}
