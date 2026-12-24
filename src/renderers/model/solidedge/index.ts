import type { ModelFormat } from '../shared/format';

export const solidedge: ModelFormat = {
  engine: 'solidedge',
  // An assembly can hold parts, each in a folder such as `JSite12`.
  needs: /^(JSite\d+\/)?((JAsmRefAttr|PSMcluster0|PartsLiteData|.Ole)$|(IOT|PSMspacemap|Display|Preview\/Structure)\/)/i,
  extensions: { par: ['par'], psm: ['psm'], asm: ['asm'] },
};
