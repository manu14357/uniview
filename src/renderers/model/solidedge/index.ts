import type { ModelFormat } from '../shared/format';

export const solidedge: ModelFormat = {
  engine: 'solidedge',
  // For parts without a display mesh, and for those with nothing but sketches.
  exact: 'parasolid',
  // An assembly can hold parts, each in a folder such as `JSite12`.
  needs: /^(JSite\d+\/)?((JAsmRefAttr|PSMcluster0|PartsLiteData|.Ole)$|(IOT|PSMspacemap|Display|Preview\/Structure)\/)/i,
  extensions: { par: ['par'], psm: ['psm'], asm: ['asm'] },
};
