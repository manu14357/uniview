/* tslint:disable */
/* eslint-disable */

/**
 * The links of a page.
 */
export class PageLinks {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * The address of every link, with a NUL after it; empty for a place in the document.
     */
    addresses(): string;
    /**
     * For every link: x, y, width, height, the page it leads to or -1, and how far down there.
     */
    places(): Float32Array;
}

/**
 * The text of a page: what every run says, and where it is.
 */
export class PageText {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * For every run: x, y, width, height, angle, and 1 if it runs from right to left.
     */
    places(): Float32Array;
    /**
     * The runs, each with a NUL after it.
     */
    text(): string;
}

/**
 * A PDF file that was opened.
 */
export class PdfDocument {
    free(): void;
    [Symbol.dispose](): void;
    author(): string | undefined;
    /**
     * Draw a part of a page as RGBA; `scale` is in pixels per CSS pixel.
     */
    draw(page: number, scale: number, left: number, top: number, width: number, height: number): Uint8ClampedArray;
    links(page: number): PageLinks;
    /**
     * Open a file; `password` is empty when the reader was not asked for one.
     * `system_glyph` is the function of `systemGlyph.ts`.
     */
    constructor(data: Uint8Array, password: string, system_glyph?: Function | null);
    /**
     * Width and height of every page in CSS pixels, one after the other.
     */
    sizes(): Float32Array;
    text(page: number): PageText;
    title(): string | undefined;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_pagelinks_free: (a: number, b: number) => void;
    readonly __wbg_pdfdocument_free: (a: number, b: number) => void;
    readonly pagelinks_addresses: (a: number) => [number, number];
    readonly pagelinks_places: (a: number) => any;
    readonly pdfdocument_author: (a: number) => [number, number];
    readonly pdfdocument_draw: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => any;
    readonly pdfdocument_links: (a: number, b: number) => number;
    readonly pdfdocument_new: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly pdfdocument_sizes: (a: number) => any;
    readonly pdfdocument_text: (a: number, b: number) => number;
    readonly pdfdocument_title: (a: number) => [number, number];
    readonly pagetext_places: (a: number) => any;
    readonly pagetext_text: (a: number) => [number, number];
    readonly __wbg_pagetext_free: (a: number, b: number) => void;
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
