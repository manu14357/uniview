import type { PageLink, PageText, TextRun } from '../../pages/types';
import {
  floatsOf,
  isDisplayList,
  matrixAt,
  multiply,
  Op,
  type DisplayList,
  type Matrix,
} from './format';

const IDENTITY: Matrix = [1, 0, 0, 1, 0, 0];
/** Letters stand this far down in a line as high as their font size. */
const BASELINE = 0.82;

/** Calls `visit` for every command that shows or marks something, with its transform. */
function walk(list: DisplayList, visit: (op: number, at: number, matrix: Matrix) => void): void {
  if (!isDisplayList(list)) return;
  const { words } = list;
  const floats = floatsOf(words);
  const saved: Matrix[] = [];
  let matrix = IDENTITY;
  for (let at = words[1]; at < words[2]; at += Math.max(1, words[at] >>> 8)) {
    const op = words[at] & 0xff;
    if (op === Op.Save || op === Op.Layer) saved.push(matrix);
    else if (op === Op.Restore || op === Op.EndLayer) matrix = saved.pop() ?? IDENTITY;
    else if (op === Op.Transform) matrix = multiply(matrix, matrixAt(floats, at + 1));
    else visit(op, at + 1, matrix);
  }
}

/** The text of a page for selecting, copying and searching. */
export function textOf(list: DisplayList): PageText {
  const floats = floatsOf(list.words);
  const runs: TextRun[] = [];
  walk(list, (op, at, m) => {
    if (op === Op.Break) {
      const last = runs.at(-1);
      if (last && !/[\n\t]$/.test(last.text)) last.text += list.words[at] === 2 ? '\t' : '\n';
      return;
    }
    if (op !== Op.Text) return;
    const start = list.words[at];
    const [size, x, baseline, width] = floats.subarray(at + 3, at + 7);
    const across = Math.hypot(m[0], m[1]);
    const down = Math.hypot(m[2], m[3]);
    const top = baseline - size * BASELINE;
    const angle = (Math.atan2(m[1], m[0]) * 180) / Math.PI;
    runs.push({
      text: list.text.slice(start, start + list.words[at + 1]),
      x: m[0] * x + m[2] * top + m[4],
      y: m[1] * x + m[3] * top + m[5],
      width: width * across,
      height: size * down,
      ...(Math.abs(angle) > 0.01 && { angle }),
      ...(list.words[at + 7] & 1 && { rtl: true }),
    });
  });
  return { runs };
}

export function linksOf(list: DisplayList): PageLink[] {
  const floats = floatsOf(list.words);
  const links: PageLink[] = [];
  walk(list, (op, at, m) => {
    if (op !== Op.Link) return;
    const [x, y, width, height] = floats.subarray(at, at + 4);
    const corners = [
      [x, y],
      [x + width, y],
      [x, y + height],
      [x + width, y + height],
    ].map(([px, py]) => [m[0] * px + m[2] * py + m[4], m[1] * px + m[3] * py + m[5]]);
    const left = Math.min(...corners.map((corner) => corner[0]));
    const top = Math.min(...corners.map((corner) => corner[1]));
    const address = list.text.slice(list.words[at + 4], list.words[at + 4] + list.words[at + 5]);
    links.push({
      x: left,
      y: top,
      width: Math.max(...corners.map((corner) => corner[0])) - left,
      height: Math.max(...corners.map((corner) => corner[1])) - top,
      ...(address.startsWith('#') ? { page: Number(address.slice(1)) } : { url: address }),
    });
  });
  return links;
}
