import type { ModelFormat } from '../shared/format';

export const fusion: ModelFormat = {
  engine: 'fusion',
  // Pictures, and what Fusion draws until it has read the design.
  needs: /^(?!.*\/(OGS\.BlobFolder|Previews)\/)/,
  extensions: { f3d: ['f3d', 'f3z'] },
};
