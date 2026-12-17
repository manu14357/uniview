import type { PackedModel } from './step/engine/step';

/** The JavaScript side of an engine, as wasm-bindgen writes it. */
export interface Engine {
  default: (input: { module_or_path: string }) => Promise<unknown>;
  open: (bytes: Uint8Array) => PackedModel;
}

/** For the worker: one engine per format folder. */
export const ENGINES: Record<string, () => Promise<Engine>> = {
  step: () => import('./step/engine/step.js'),
};
