/* tslint:disable */
/* eslint-disable */

export class Engine {
    free(): void;
    [Symbol.dispose](): void;
    add(piece: Uint8Array): void;
    /**
     * The complete text of a cell.
     */
    cell(doc: number, sheet: number, row: number, col: number): string;
    close(doc: number): void;
    /**
     * A range as text with tabs between the cells.
     */
    copy(doc: number, sheet: number, r0: number, c0: number, r1: number, c1: number): string;
    /**
     * The display list of a drawing of a sheet in a box of this size, in
     * pixels at 100 %: `{ words, text }`.
     */
    drawing(doc: number, sheet: number, number: number, width: number, height: number): any;
    /**
     * A file of so many bytes comes piece by piece; 0 when it does not come after all.
     */
    expect(size: number): void;
    /**
     * The sheet to show first when `wanted` is asked for.
     */
    first(doc: number, wanted: number): number;
    /**
     * Read a sheet's first rows if needed, and tell about it as JSON.
     */
    head(doc: number, sheet: number): string;
    /**
     * Row heights: pairs of a first row and the pixels from there on.
     */
    heights(doc: number, sheet: number): Uint32Array;
    /**
     * Merged areas, four numbers each.
     */
    merges(doc: number, sheet: number): Uint32Array;
    /**
     * Read some more rows: about a millisecond. True when all are read.
     */
    more(doc: number, sheet: number): boolean;
    constructor(measurer: any);
    /**
     * Open a file as the document with the number `doc`, which must be closed
     * one day. `now` is the time as a serial number.
     */
    open(doc: number, data: Uint8Array, kind: string, password: string | null | undefined, now: number): void;
    /**
     * Open the file that was added.
     */
    open_added(doc: number, kind: string, now: number): void;
    /**
     * A picture that a display list names: `{ type, bytes, width, height }`,
     * or `null` if it cannot be shown.
     */
    picture(doc: number, number: number): any;
    /**
     * Sheet, rows and columns that a link within the workbook leads to.
     */
    place(doc: number, text: string, from: number): Uint32Array | undefined;
    /**
     * Rows that are read by now; infinite when that is all of them.
     */
    read_rows(doc: number, sheet: number): number;
    /**
     * Names of the sheets, as JSON.
     */
    sheets(doc: number): string;
    /**
     * The cells from row `r0` and column `c0` to `r1` and `c1`; `known` looks
     * are not sent again.
     */
    tile(doc: number, sheet: number, r0: number, c0: number, r1: number, c1: number, known: number): Uint8Array;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_engine_free: (a: number, b: number) => void;
    readonly engine_add: (a: number, b: number, c: number) => void;
    readonly engine_cell: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_close: (a: number, b: number) => void;
    readonly engine_copy: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly engine_drawing: (a: number, b: number, c: number, d: number, e: number, f: number) => any;
    readonly engine_expect: (a: number, b: number) => [number, number];
    readonly engine_first: (a: number, b: number, c: number) => number;
    readonly engine_head: (a: number, b: number, c: number) => [number, number];
    readonly engine_heights: (a: number, b: number, c: number) => [number, number];
    readonly engine_merges: (a: number, b: number, c: number) => [number, number];
    readonly engine_more: (a: number, b: number, c: number) => number;
    readonly engine_new: (a: any) => number;
    readonly engine_open: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number];
    readonly engine_open_added: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_picture: (a: number, b: number, c: number) => any;
    readonly engine_place: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_read_rows: (a: number, b: number, c: number) => number;
    readonly engine_sheets: (a: number, b: number) => [number, number];
    readonly engine_tile: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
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
