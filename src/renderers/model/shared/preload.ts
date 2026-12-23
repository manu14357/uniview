import { formatFromName } from '../../../core/formats';
import type { LargeFile } from '../../../core/largeFile';
import type { SupportedFormat } from '../../../core/types';
import { engineFor, MODEL_FORMATS } from '../formats';
import { formatLength } from './lengths';
import { openModel, prepareModelEngine } from './modelClient';
import type { ModelScene } from './protocol';

/** One triangle and one line, drawn once so that the GPU driver builds the shaders. */
const FIRST_SCENE: ModelScene = {
  info: {
    version: '',
    yUp: false,
    transparent: false,
    bounds: [0, 0, 0, 1, 1, 1],
    notes: [],
    meshes: [[0, 3, 0, 2, 1, 1, 1, 0]],
    nodes: [{ name: '' }],
  },
  blocks: [{ vertices: new Uint8Array(60), indices: new Uint32Array([0, 1, 2]), edges: new Float32Array(6) }],
  matrices: new Float32Array(12),
  links: new Uint32Array(3),
};

function enginesFor(extension: string): string[] {
  const format = formatFromName(`file.${extension}`) ?? (extension as SupportedFormat);
  return MODEL_FORMATS.filter((model) => format in model.extensions).map((model) => model.engine);
}

let view: Promise<void> | null = null;

type OnLook = NonNullable<Parameters<typeof openModel>[3]>;
interface StartedRead {
  reading: ReturnType<typeof openModel>;
  /** What there was to see before the viewer took over. */
  soFar?: Parameters<OnLook>[0];
  onLook?: OnLook;
  onProgress?: (fraction: number) => void;
  /** There are no bytes to read it from again. */
  isKept?: boolean;
}

/** Reads started before the 3D viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, StartedRead>();

/**
 * Start reading a 3D file as soon as its bytes are there: the worker reads
 * while the page shows the viewer. The viewer takes the result with
 * {@link takeModelRead}. `data` itself is kept; the worker gets a copy, or
 * all of a `large` file of which `data` is the start. `signal` is aborted when
 * the file is closed.
 */
export function startModelRead(
  format: SupportedFormat,
  fileName: string,
  data: ArrayBuffer,
  large?: LargeFile,
  signal?: AbortSignal,
): StartedRead['reading'] | undefined {
  if (typeof Worker === 'undefined') return undefined;
  const read: StartedRead = {
    reading: openModel(
      engineFor(format, data),
      fileName,
      large ?? data.slice(0),
      (soFar) => {
        read.soFar = soFar;
        read.onLook?.(soFar);
      },
      (fraction) => read.onProgress?.(fraction),
      signal,
    ),
  };
  read.reading.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, read);
  return read.reading;
}

/** Gives the viewer a model that is already read, in place of the bytes in `data`. */
export function keepModelRead(data: ArrayBuffer, scene: ModelScene): void {
  started.set(data, { reading: Promise.resolve({ scene, readMs: 0 }), isKept: true });
}

/** The read that {@link startModelRead} started for these bytes, once. The callbacks are as for {@link openModel}. */
export function takeModelRead(data: ArrayBuffer, onLook: OnLook, onProgress?: StartedRead['onProgress']): StartedRead['reading'] | undefined {
  const read = started.get(data);
  if (!read) return undefined;
  if (!read.isKept) started.delete(data);
  read.onLook = onLook;
  read.onProgress = onProgress;
  if (read.soFar) onLook(read.soFar);
  return read.reading;
}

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
  // Programs share some extensions, such as `prt`: then there is an engine for each.
  const engines = extension ? enginesFor(extension) : [undefined];
  await Promise.all([view, ...engines.map(prepareModelEngine)]);
}
