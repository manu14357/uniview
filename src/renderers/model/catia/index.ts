import type { ModelFormat } from '../shared/format';

export const catia: ModelFormat = {
  engine: 'catia',
  extensions: { catpart: ['catpart'], catproduct: ['catproduct'], cgr: ['cgr'] },
  detect: (_head, ascii) => (ascii.startsWith('V5_CFV2') ? 'catpart' : null),
};
