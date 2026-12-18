import type { ModelFormat } from '../shared/format';

export const creo: ModelFormat = {
  engine: 'creo',
  extensions: { prt: ['prt'], asm: ['asm'] },
  detect: (_head, ascii) => {
    const kind = /^#UGC:\d ([PA])/.exec(ascii)?.[1];
    return kind === 'P' ? 'prt' : kind === 'A' ? 'asm' : null;
  },
};
