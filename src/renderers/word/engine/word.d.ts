/* tslint:disable */
/* eslint-disable */

/**
 * All open documents by the numbers that the page gave them, and the fonts they share.
 */
export class Word {
    free(): void;
    [Symbol.dispose](): void;
    close(id: number): void;
    /**
     * The display list of a page: `{ words, text }`.
     */
    draw(id: number, index: number): any;
    constructor(measurer: any);
    /**
     * Lay out one more page. `false`: all pages are there.
     */
    nextPage(id: number): boolean;
    /**
     * Open a file and lay out its first page: `{ title, author, savedPages }`.
     */
    open(id: number, bytes: Uint8Array, password?: string | null): any;
    /**
     * Width, height and version of the pages from `first` on, one after the other.
     */
    pages(id: number, first: number): Float32Array;
    /**
     * `{ type, bytes, width, height }`, or `null` if it cannot be shown.
     */
    picture(id: number, number: number): any;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_word_free: (a: number, b: number) => void;
    readonly word_close: (a: number, b: number) => void;
    readonly word_draw: (a: number, b: number, c: number) => [number, number, number];
    readonly word_new: (a: any) => number;
    readonly word_nextPage: (a: number, b: number) => [number, number, number];
    readonly word_open: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number];
    readonly word_pages: (a: number, b: number, c: number) => [number, number, number];
    readonly word_picture: (a: number, b: number, c: number) => [number, number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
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
