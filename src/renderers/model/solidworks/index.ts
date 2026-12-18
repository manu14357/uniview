import type { ModelFormat } from '../shared/format';

export const solidworks: ModelFormat = {
  engine: 'solidworks',
  extensions: { sldprt: ['sldprt'], sldasm: ['sldasm'] },
  mime: { 'model/vnd.solidworks.part': 'sldprt' },
};
