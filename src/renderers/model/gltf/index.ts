import type { ModelFormat } from '../shared/format';

export const gltf: ModelFormat = {
  engine: 'gltf',
  extensions: { glb: ['glb'], gltf: ['gltf'] },
  mime: { 'model/gltf-binary': 'glb', 'model/gltf+json': 'gltf' },
  gather: () => import('./gather').then(({ gather }) => gather),
  detect: (head, ascii) => {
    if (ascii.startsWith('glTF')) return 'glb';
    if (!/^(ï»¿)?\s*\{/.test(ascii)) return null;
    const json = String.fromCharCode(...head);
    return /"asset"\s*:\s*\{[^{}]*"version"\s*:\s*"/.test(json) ? 'gltf' : null;
  },
};
