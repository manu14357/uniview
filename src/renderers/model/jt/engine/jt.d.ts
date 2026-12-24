/* tslint:disable */
/* eslint-disable */

/**
 * A model ready for the viewer. Each buffer can be taken once.
 */
export class PackedModel {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Parts, mesh ranges, bounds and notes as JSON; see `protocol.ts`.
     */
    info(): string;
    /**
     * Of each block its vertices, indices and edge lines, one after the other.
     */
    takeBlocks(): Array<any>;
    /**
     * Per placed mesh: mesh, node, and the node's colour as RGBA bytes.
     */
    takeLinks(): Uint32Array;
    /**
     * Per placed mesh its 3x4 matrix, row by row.
     */
    takeMatrices(): Float32Array;
}

/**
 * From now on `callback` gets what there is of a scene now and then, each time
 * only what is new. Without one, scenes are only shown whole.
 */
export function onLook(callback?: Function | null): void;

export function open(bytes: Uint8Array): PackedModel;

/**
 * See [`outline`]. First how many segments to take, then for each where it
 * starts and its length, and then the start of the small file. Nothing if a
 * picture needs more than `most` bytes.
 */
export function outline(start: Uint8Array, most: number): Uint8Array;

/**
 * A panic ends the engine with no more than "unreachable" otherwise.
 */
export function report_panics(): void;

/**
 * Reads a small built-in file. Browsers compile a function when it first runs;
 * after this the first file opens as fast as later ones.
 */
export function warmUp(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly open: (a: number, b: number) => [number, number, number];
    readonly outline: (a: number, b: number, c: number) => [number, number, number, number];
    readonly warmUp: () => void;
    readonly __wbg_packedmodel_free: (a: number, b: number) => void;
    readonly onLook: (a: number) => void;
    readonly packedmodel_info: (a: number) => [number, number];
    readonly packedmodel_takeBlocks: (a: number) => any;
    readonly packedmodel_takeLinks: (a: number) => any;
    readonly packedmodel_takeMatrices: (a: number) => any;
    readonly report_panics: () => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
