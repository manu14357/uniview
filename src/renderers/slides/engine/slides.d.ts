/* tslint:disable */
/* eslint-disable */

/**
 * All open presentations, and the fonts they share.
 */
export class Slides {
    free(): void;
    [Symbol.dispose](): void;
    close(id: number): void;
    constructor(measurer: any);
    notes(id: number, index: number): string;
    /**
     * Open a file: `{ id, slides, width, height, title, author }`.
     */
    open(bytes: Uint8Array, password?: string | null): any;
    /**
     * `{ type, bytes, width, height }`, or `null` if it cannot be shown.
     */
    picture(id: number, number: number): any;
    /**
     * The display list of a slide: `{ words, text }`.
     */
    slide(id: number, index: number): any;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_slides_free: (a: number, b: number) => void;
    readonly slides_close: (a: number, b: number) => void;
    readonly slides_new: (a: any) => number;
    readonly slides_notes: (a: number, b: number, c: number) => [number, number, number, number];
    readonly slides_open: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly slides_picture: (a: number, b: number, c: number) => [number, number, number];
    readonly slides_slide: (a: number, b: number, c: number) => [number, number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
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
