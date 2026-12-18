import type { ModelFormat } from '../shared/format';

export const parasolid: ModelFormat = {
  engine: 'parasolid',
  extensions: { x_t: ['x_t', 'xmt_txt'], x_b: ['x_b', 'xmt_bin'] },
  detect: (_head, ascii) => (ascii.startsWith('**ABCDEFGHIJKLMNOPQRSTUVWXYZ') ? 'x_t' : null),
};
