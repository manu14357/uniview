import type { ModelFormat } from '../shared/format';

export const inventor: ModelFormat = {
  engine: 'inventor',
  // Not the saved picture, the second of these.
  needs: /^(?!CacheGraphics\/|.Zrxrt4arFafyu34gYa3l3ohgHg$|RSeStorage\/RSeDbRevisionInfo$)/,
  extensions: { ipt: ['ipt'], iam: ['iam'] },
};
