import type { ModelFormat } from '../shared/format';

export const usd: ModelFormat = {
  engine: 'usd',
  needs: /\.usd[acz]?$/i,
  extensions: { usd: ['usd', 'usda', 'usdc'], usdz: ['usdz'] },
  mime: { 'model/vnd.usdz+zip': 'usdz', 'model/vnd.usda': 'usd' },
  gather: () => import('./gather').then(({ gather }) => gather),
  detect: (_head, ascii) => (/^(#usda |PXR-USDC)/.test(ascii) ? 'usd' : null),
};
