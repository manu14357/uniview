import type { ModelFormat } from '../shared/format';

export const iges: ModelFormat = {
  engine: 'iges',
  extensions: { iges: ['iges', 'igs'] },
  mime: { 'model/iges': 'iges', 'application/iges': 'iges' },
  // Column 73 of the first card names the start section.
  detect: (_head, ascii) => (/^.{72}S {0,6}0*1\s*[\r\n]/.test(ascii) ? 'iges' : null),
};
