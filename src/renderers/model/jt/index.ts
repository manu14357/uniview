import type { ModelFormat } from '../shared/format';

/**
 * NX puts a table in front of its display models: a version, the number of JT
 * documents and where each starts. The first follows right behind the table.
 */
function isTable(head: Uint8Array): boolean {
  if (head.length < 28) return false;
  const view = new DataView(head.buffer, head.byteOffset, head.byteLength);
  const [version, count] = [view.getUint32(0, true), view.getUint32(4, true)];
  if (version < 8 || version > 9 || count === 0 || view.getUint32(8, true) !== 0) return false;
  const size = version === 9 ? 16 : 8;
  return view.getUint32(12 + size / 2, true) === 12 + size * count;
}

export const jt: ModelFormat = {
  engine: 'jt',
  extensions: { jt: ['jt'] },
  mime: { 'model/jt': 'jt' },
  detect: (head, ascii) => (/^Version \d+\.\d+ JT/.test(ascii) || isTable(head) ? 'jt' : null),
};
