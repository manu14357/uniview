import type { ModelFormat } from '../shared/format';

export const acis: ModelFormat = {
  engine: 'acis',
  // The others are from Autodesk's branch of ACIS.
  extensions: { sat: ['sat', 'asat', 'smt'], sab: ['sab', 'asab', 'smb', 'smbh'] },
  detect: (_head, ascii) => (/^(ACIS|ASM) BinaryFile/.test(ascii) ? 'sab' : null),
};
