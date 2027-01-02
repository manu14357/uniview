import type { ModelFormat } from '../shared/format';

/** Triangles and little else: what 3D printers and modelling programs exchange. */
export const mesh: ModelFormat = {
  engine: 'mesh',
  extensions: { stl: ['stl'], obj: ['obj'], '3mf': ['3mf'] },
  mime: {
    'model/stl': 'stl',
    'model/x.stl-ascii': 'stl',
    'model/x.stl-binary': 'stl',
    'application/sla': 'stl',
    'application/vnd.ms-pki.stl': 'stl',
    'model/obj': 'obj',
    'model/3mf': '3mf',
    'application/vnd.ms-package.3dmanufacturing-3dmodel+xml': '3mf',
  },
  // Nothing marks the binary form of STL.
  detect: (head) => (/^\s*solid\b[^]*?\bfacet\s+normal\b/i.test(String.fromCharCode(...head)) ? 'stl' : null),
};
