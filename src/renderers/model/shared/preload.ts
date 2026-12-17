import { formatFromName } from '../../../core/formats';
import type { SupportedFormat } from '../../../core/types';
import { MODEL_FORMATS } from '../formats';
import { prepareModelEngine } from './modelClient';
import type { ModelScene } from './protocol';

/** One triangle and one line, drawn once so that the GPU driver builds the shaders. */
const FIRST_SCENE: ModelScene = {
  info: {
    version: '',
    yUp: false,
    transparent: false,
    bounds: [0, 0, 0, 1, 1, 1],
    notes: [],
    meshes: [[0, 3, 0, 2, 1, 1, 1]],
    nodes: [{ name: '' }],
  },
  vertices: new Uint8Array(60),
  indices: new Uint32Array([0, 1, 2]),
  edges: new Float32Array(6),
  matrices: new Float32Array(12),
  links: new Uint32Array(3),
};

let view: Promise<void> | null = null;

async function prepareView() {
  const [{ ModelView }, { modelPalette }] = await Promise.all([
    import('./ModelView'),
    import('./palette'),
    import('./ModelRenderer'),
  ]);
  // Leaves its canvas and shaders for the view of the first model.
  const first = new ModelView(document.createElement('div'), modelPalette('light'));
  first.setScene(FIRST_SCENE);
  first.destroy();
}

/**
 * Get ready to show a 3D file: load the 3D viewer and the engine of a format,
 * given as an extension such as `step`. Call it when such a file is likely to
 * be opened next, for example once your page is idle. UniView does the same by
 * itself when it is given a 3D file, at the same time as it loads the file.
 */
export async function preloadModel(extension: string): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  const format = formatFromName(`file.${extension}`) ?? (extension as SupportedFormat);
  const engines = MODEL_FORMATS.filter((model) => format in model.extensions).map((model) => model.engine);
  view ??= prepareView().catch((error: unknown) => {
    view = null;
    throw error;
  });
  // Only the bytes tell which engine reads an extension that programs share.
  await Promise.all([view, ...(engines.length === 1 ? engines.map(prepareModelEngine) : [])]);
}
