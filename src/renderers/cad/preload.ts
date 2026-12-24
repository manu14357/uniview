import { prepareCadEngine } from './cadClient';
import { SEGMENT_STRIDE, VERTEX_STRIDE, PATTERN_ROW, type CadKind, type CadScene } from './protocol';

/** One of everything, drawn once so that the GPU driver builds the shaders. */
const FIRST_SCENE: CadScene = {
  layout: 'Model',
  origin: [0, 0],
  bounds: [0, 0, 1, 1],
  paper: [0, 0, 1, 1],
  segments: new ArrayBuffer(SEGMENT_STRIDE),
  segmentCount: 1,
  points: new ArrayBuffer(VERTEX_STRIDE),
  pointCount: 1,
  fills: new ArrayBuffer(VERTEX_STRIDE * 3),
  fillCount: 3,
  patterns: new Float32Array(PATTERN_ROW),
  patternCount: 1,
  labels: [],
  pictures: [],
  notes: [],
  layerNames: ['0'],
  stats: { strokes: 1, fills: 1, skipped: 0, truncated: false },
  compileMs: 0,
};

let prepared: Promise<void> | null = null;
const engines = new Set<CadKind>();

/**
 * Get ready to show a drawing: load the CAD viewer and the engine for DWG and
 * DXF files (about 2 MB compressed), and let the engine warm up on a small
 * built-in drawing. With `'slddrw'` or `'idw'` it is the one for SolidWorks or
 * Inventor drawings. Call it when a CAD file is likely to be opened next, for
 * example once your page is idle. UniView does the same by itself when it is given a
 * CAD file, at the same time as it loads the file.
 */
export function preloadCad(kind: CadKind = 'dwg'): Promise<void> {
  if (typeof Worker === 'undefined') return Promise.resolve(); // server rendering
  const engine = kind === 'dxf' ? 'dwg' : kind;
  if (!engines.has(engine)) prepareCadEngine(engine);
  engines.add(engine);
  prepared ??= (async () => {
    const [{ CadView }, { cadPalette }] = await Promise.all([
      import('./CadView'),
      import('./palette'),
      import('./CadRenderer'),
    ]);
    // Leaves its canvas and shaders for the view of the first drawing.
    const view = new CadView(document.createElement('div'), cadPalette('light', true));
    view.setScene(FIRST_SCENE, () => true);
    view.rehearse();
    view.destroy();
  })().catch((error: unknown) => {
    prepared = null;
    throw error;
  });
  return prepared;
}
