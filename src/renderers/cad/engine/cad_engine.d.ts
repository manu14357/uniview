/* tslint:disable */
/* eslint-disable */

/**
 * Typed-array form of a compiled [`Scene`].
 */
export class CompiledScene {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * `[minX, minY, maxX, maxY]` relative to [`Self::origin`].
     */
    bounds(): Float32Array;
    fill_colors(): Uint8Array;
    fill_flags(): Uint8Array;
    fill_layers(): Uint16Array;
    fill_positions(): Float32Array;
    /**
     * JSON array of text runs for the browser to draw with a system font:
     * `{t, x, y, ax, ay, h, w, ha, va, ob, bk, ud, c, a7, op, l}`, plus
     * `fx, fy, fl` (start and length) for fit and aligned text.
     */
    labels(): string;
    /**
     * Layer names as JSON, indexed by the `*_layers` arrays.
     */
    layer_names(): string;
    line_colors(): Uint8Array;
    line_dash(): Float32Array;
    line_flags(): Uint8Array;
    line_indices(): Uint32Array;
    line_layers(): Uint16Array;
    line_patterns(): Uint16Array;
    line_positions(): Float32Array;
    /**
     * Lineweight per line vertex in hundredths of a millimetre (0 = hairline).
     */
    line_weights(): Uint8Array;
    /**
     * Drawing-space point that the relative positions are measured from.
     */
    origin(): Float64Array;
    /**
     * Paper rectangle of a layout tab, relative to the origin; empty for model space.
     */
    paper(): Float32Array;
    /**
     * Unscaled pattern element lengths, all patterns back to back.
     */
    pattern_elements(): Float32Array;
    /**
     * `[start, length]` pairs into [`Self::pattern_elements`], one per pattern.
     */
    pattern_offsets(): Uint32Array;
    point_colors(): Uint8Array;
    point_flags(): Uint8Array;
    point_layers(): Uint16Array;
    point_positions(): Float32Array;
    /**
     * Compile statistics as JSON.
     */
    stats(): string;
}

/**
 * An opened drawing. Kept alive in the worker so switching layouts only
 * recompiles instead of re-reading the file.
 */
export class Drawing {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Compile model space (`"Model"` or an empty name) or a layout tab.
     */
    compile(layout: string): CompiledScene;
    /**
     * Drawing metadata as JSON: file version, units, layout tabs and layers.
     */
    info(): string;
    /**
     * Read a DWG (`is_dxf == false`) or DXF (ASCII or binary) file.
     */
    constructor(bytes: Uint8Array, is_dxf: boolean);
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_compiledscene_free: (a: number, b: number) => void;
    readonly __wbg_drawing_free: (a: number, b: number) => void;
    readonly compiledscene_bounds: (a: number) => [number, number];
    readonly compiledscene_fill_colors: (a: number) => [number, number];
    readonly compiledscene_fill_flags: (a: number) => [number, number];
    readonly compiledscene_fill_layers: (a: number) => [number, number];
    readonly compiledscene_fill_positions: (a: number) => [number, number];
    readonly compiledscene_labels: (a: number) => [number, number];
    readonly compiledscene_layer_names: (a: number) => [number, number];
    readonly compiledscene_line_colors: (a: number) => [number, number];
    readonly compiledscene_line_dash: (a: number) => [number, number];
    readonly compiledscene_line_flags: (a: number) => [number, number];
    readonly compiledscene_line_indices: (a: number) => [number, number];
    readonly compiledscene_line_layers: (a: number) => [number, number];
    readonly compiledscene_line_patterns: (a: number) => [number, number];
    readonly compiledscene_line_positions: (a: number) => [number, number];
    readonly compiledscene_line_weights: (a: number) => [number, number];
    readonly compiledscene_origin: (a: number) => [number, number];
    readonly compiledscene_paper: (a: number) => [number, number];
    readonly compiledscene_pattern_elements: (a: number) => [number, number];
    readonly compiledscene_pattern_offsets: (a: number) => [number, number];
    readonly compiledscene_point_colors: (a: number) => [number, number];
    readonly compiledscene_point_flags: (a: number) => [number, number];
    readonly compiledscene_point_layers: (a: number) => [number, number];
    readonly compiledscene_point_positions: (a: number) => [number, number];
    readonly compiledscene_stats: (a: number) => [number, number];
    readonly drawing_compile: (a: number, b: number, c: number) => number;
    readonly drawing_info: (a: number) => [number, number];
    readonly drawing_new: (a: number, b: number, c: number) => [number, number, number];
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
