import type { ModelFormat } from '../shared/format';

export const solidworks: ModelFormat = {
  engine: 'solidworks',
  needs: /(^|\/)((swXmlContents|FaceTessellations)\/|(DisplayLists|LocalBodies|Config-0|Config-\d+-Partition)(__ZLB)?$)/,
  extensions: { sldprt: ['sldprt'], sldasm: ['sldasm'] },
  mime: { 'model/vnd.solidworks.part': 'sldprt' },
};
