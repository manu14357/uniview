import type { ModelFormat } from '../shared/format';

export const jt: ModelFormat = {
  engine: 'jt',
  extensions: { jt: ['jt'] },
  mime: { 'model/jt': 'jt' },
  detect: (_head, ascii) => (/^Version \d+\.\d+ JT/.test(ascii) ? 'jt' : null),
};
