/** Beyond so many changes two texts have little to do with each other, and to find each one takes too long. */
const MOST_CHANGES = 1500;

/** One row of two texts beside each other: the numbers of its lines, or `null` where one side has none. */
export interface DiffRow {
  left: number | null;
  right: number | null;
  isSame: boolean;
}

export interface Difference {
  rows: DiffRow[];
  /** The rows where each change begins. */
  changes: number[];
  /** They differ too much: what is between the same beginning and end is one change. */
  isRough: boolean;
}

/** Each line as a number, the same one for the same line: numbers are compared much faster. */
function numbered(left: readonly string[], right: readonly string[]): [Int32Array, Int32Array] {
  const known = new Map<string, number>();
  const number = (line: string) => {
    let own = known.get(line);
    if (own === undefined) {
      own = known.size;
      known.set(line, own);
    }
    return own;
  };
  return [Int32Array.from(left, number), Int32Array.from(right, number)];
}

/**
 * The pairs of lines that two texts have in common, as the shortest way from
 * one to the other (Myers, 1986). `null` when it is longer than `MOST_CHANGES`.
 */
function commonLines(a: Int32Array, b: Int32Array): [number, number][] | null {
  const most = Math.min(a.length + b.length, MOST_CHANGES);
  // How far it goes on each diagonal, and how that was after each step.
  const far = new Int32Array(2 * most + 3);
  const middle = most + 1;
  const steps: Int32Array[] = [];
  for (let changes = 0; changes <= most; changes++) {
    for (let diagonal = -changes; diagonal <= changes; diagonal += 2) {
      const isDown = diagonal === -changes || (diagonal !== changes && far[middle + diagonal - 1] < far[middle + diagonal + 1]);
      let x = isDown ? far[middle + diagonal + 1] : far[middle + diagonal - 1] + 1;
      let y = x - diagonal;
      while (x < a.length && y < b.length && a[x] === b[y]) {
        x++;
        y++;
      }
      far[middle + diagonal] = x;
      if (x < a.length || y < b.length) continue;
      const common: [number, number][] = [];
      for (let back = changes; back >= 0; back--) {
        const own = x - y;
        // Before the first step there was nothing but the same lines.
        const last = back ? steps[back - 1] : null;
        const at = (place: number) => last![place + back - 1] ?? -1;
        const wasDown = last !== null && (own === -back || (own !== back && at(own - 1) < at(own + 1)));
        const startX = last === null ? 0 : wasDown ? at(own + 1) : at(own - 1);
        const startY = last === null ? 0 : startX - (wasDown ? own + 1 : own - 1);
        const firstX = last === null ? 0 : wasDown ? startX : startX + 1;
        while (x > firstX) common.push([--x, --y]);
        [x, y] = [startX, startY];
      }
      return common.reverse();
    }
    // Only the diagonals that were reached: -changes … changes.
    steps.push(far.slice(middle - changes, middle + changes + 1));
  }
  return null;
}

/** What is different in two texts, line by line. */
export function differenceOf(left: readonly string[], right: readonly string[]): Difference {
  const [a, b] = numbered(left, right);
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;

  const found = commonLines(a.subarray(start, a.length - end), b.subarray(start, b.length - end));
  const rows: DiffRow[] = [];
  const changes: number[] = [];
  let [x, y] = [0, 0];
  const goTo = (nextX: number, nextY: number) => {
    if (x < nextX || y < nextY) changes.push(rows.length);
    while (x < nextX || y < nextY) rows.push({ left: x < nextX ? x++ : null, right: y < nextY ? y++ : null, isSame: false });
  };
  const same = (count: number) => {
    for (; count > 0; count--) rows.push({ left: x++, right: y++, isSame: true });
  };
  same(start);
  for (const [nextX, nextY] of found ?? []) {
    goTo(start + nextX, start + nextY);
    same(1);
  }
  goTo(a.length - end, b.length - end);
  same(end);
  return { rows, changes, isRough: found === null };
}

/** Where two lines begin to differ, and where they are the same again. */
export function changedPart(one: string, other: string): { from: number; to: number } {
  const most = Math.min(one.length, other.length);
  let from = 0;
  while (from < most && one[from] === other[from]) from++;
  let end = 0;
  while (end < most - from && one[one.length - 1 - end] === other[other.length - 1 - end]) end++;
  return { from, to: one.length - end };
}
