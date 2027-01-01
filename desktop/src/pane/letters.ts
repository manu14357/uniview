import type { Entry } from '../entry';

/**
 * The entry that typed letters lead to, or -1. More letters stay with an entry that still fits;
 * the same letter again goes to the next one.
 */
export function findByLetters(order: readonly Entry[], at: number, letters: string): number {
  const typed = letters.toLowerCase();
  const isSame = [...typed].every((letter) => letter === typed[0]);
  const wanted = isSame ? typed[0] : typed;
  const first = isSame ? at + 1 : Math.max(at, 0);
  for (let n = 0; n < order.length; n++) {
    const place = (first + n) % order.length;
    if (order[place].name.toLowerCase().startsWith(wanted)) return place;
  }
  return -1;
}
