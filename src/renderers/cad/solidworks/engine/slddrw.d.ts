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
 * A drawn sheet. Each buffer can be taken once.
 */
export class SheetScene {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * The sheet, also when something is beside it.
     */
    bounds(): Float32Array;
    fills(): Uint8Array;
    labels(): string;
    layer_names(): string;
    notes(): string;
    origin(): Float64Array;
    paper(): Float32Array;
    pattern_elements(): Float32Array;
    pattern_offsets(): Uint32Array;
    /**
     * A picture as a PNG or BMP file.
     */
    picture(index: number): Uint8Array;
    /**
     * Left, bottom, right and top of every picture.
     */
    picture_boxes(): Float32Array;
    points(): Uint8Array;
    segments(): Uint8Array;
    stats(): string;
}

/**
 * An opened drawing.
 */
export class SolidWorksDrawing {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Draw the sheet with this name, or the first one.
     */
    compile(layout: string): SheetScene;
    /**
     * What is in the file, as the JSON of `CadDrawingInfo`.
     */
    info(): string;
    constructor(bytes: Uint8Array);
}

/**
 * From now on `callback` gets what there is of a scene now and then, each time
 * only what is new. Without one, scenes are only shown whole.
 */
export function onLook(callback?: Function | null): void;

/**
 * A panic ends the engine with no more than "unreachable" otherwise.
 */
export function report_panics(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_sheetscene_free: (a: number, b: number) => void;
    readonly __wbg_solidworksdrawing_free: (a: number, b: number) => void;
    readonly sheetscene_bounds: (a: number) => [number, number];
    readonly sheetscene_fills: (a: number) => any;
    readonly sheetscene_labels: (a: number) => [number, number];
    readonly sheetscene_layer_names: (a: number) => [number, number];
    readonly sheetscene_notes: (a: number) => [number, number];
    readonly sheetscene_origin: (a: number) => [number, number];
    readonly sheetscene_paper: (a: number) => [number, number];
    readonly sheetscene_pattern_elements: (a: number) => [number, number];
    readonly sheetscene_pattern_offsets: (a: number) => [number, number];
    readonly sheetscene_picture: (a: number, b: number) => [number, number];
    readonly sheetscene_picture_boxes: (a: number) => [number, number];
    readonly sheetscene_points: (a: number) => any;
    readonly sheetscene_segments: (a: number) => any;
    readonly sheetscene_stats: (a: number) => [number, number];
    readonly solidworksdrawing_compile: (a: number, b: number, c: number) => number;
    readonly solidworksdrawing_info: (a: number) => [number, number];
    readonly solidworksdrawing_new: (a: number, b: number) => [number, number, number];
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
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __externref_table_dealloc: (a: number) => void;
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
