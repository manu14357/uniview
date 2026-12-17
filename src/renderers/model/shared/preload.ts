import { formatFromName } from '../../../core/formats';
import type { SupportedFormat } from '../../../core/types';
import { MODEL_FORMATS } from '../formats';
import { formatLength } from './lengths';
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

function enginesFor(extension: string): string[] {
  const format = formatFromName(`file.${extension}`) ?? (extension as SupportedFormat);
  return MODEL_FORMATS.filter((model) => format in model.extensions).map((model) => model.engine);
}

let view: Promise<void> | null = null;

async function prepareView() {
  const [{ ModelView }, { modelPalette }] = await Promise.all([
    import('./ModelView'),
    import('./palette'),
    import('./ModelRenderer'),
  ]);
  // Leaves its canvas and shaders for the view of the first model.
  const first = new ModelView(document.createElement('div'), modelPalette('light'));
  formatLength(0); // browsers load their number formats at the first use
  first.setScene(FIRST_SCENE);
  first.destroy();
}

/**
 * Get ready to show a 3D file: load the 3D viewer and, if you give an
 * extension such as `step`, the engine of that format. Call it when such a file is likely to
 * be opened next, for example once your page is idle. UniView does the same by
 * itself when it is given a 3D file, at the same time as it loads the file.
 */
export async function preloadModel(extension?: string): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  view ??= prepareView().catch((error: unknown) => {
    view = null;
    throw error;
  });
  // Programs share some extensions, such as `prt`. Only the bytes tell which
  // engine it takes: get the first ready, as it must not wait for the others.
  await Promise.all([view, prepareModelEngine(extension ? enginesFor(extension)[0] : undefined)]);
}
