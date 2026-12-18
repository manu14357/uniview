import type { ModelFormat } from '../shared/format';

export const step: ModelFormat = {
  engine: 'step',
  extensions: { step: ['step', 'stp', 'p21', 'stpz'] },
  mime: { 'model/step': 'step', 'application/step': 'step', 'application/x-step': 'step' },
  detect: (_head, ascii) => (/^\s*ISO-10303-21\s*;/.test(ascii) ? 'step' : null),
};
