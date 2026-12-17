import type { ModelFormat } from '../shared/format';

export const freecad: ModelFormat = {
  engine: 'freecad',
  extensions: { fcstd: ['fcstd'] },
  mime: { 'application/x-extension-fcstd': 'fcstd' },
};
