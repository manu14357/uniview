import type { ModelFormat } from '../shared/format';

export const nx: ModelFormat = {
  engine: 'nx',
  extensions: { prt: ['prt'] },
  detect: (_head, ascii) => (ascii.startsWith('SPLMSSTR') ? 'prt' : null),
};
