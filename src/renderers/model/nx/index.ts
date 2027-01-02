import type { ModelFormat } from '../shared/format';

export const nx: ModelFormat = {
  engine: 'nx',
  // For parts without a display mesh.
  exact: 'parasolid',
  needs: /(^|\/)(UG_PART\/(UG_PART|DisplayJT|JT|ExternalReferences)|FastLoad\/(JT|RMFastLoad))$/,
  extensions: { prt: ['prt'] },
  detect: (_head, ascii) => (ascii.startsWith('SPLMSSTR') ? 'prt' : null),
};
