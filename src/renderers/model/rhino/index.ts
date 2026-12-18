import type { ModelFormat } from '../shared/format';

export const rhino: ModelFormat = {
  engine: 'rhino',
  exact: 'rhino_exact',
  extensions: { '3dm': ['3dm'] },
  mime: { 'model/vnd.3dm': '3dm' },
  detect: (_head, ascii) => (ascii.startsWith('3D Geometry File Format ') ? '3dm' : null),
};
