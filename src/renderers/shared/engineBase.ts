let base: string | null = null;

/**
 * Serve the document engines (`pdf_bg.wasm`, `sheet_bg.wasm` and so on) from
 * your own folder instead of the copies bundled with the package, for example
 * from a CDN.
 */
export function setDocumentEngineBase(url: string | null): void {
  base = url && (url.endsWith('/') ? url : `${url}/`);
}

/** Where the page finds the engine `name`; `bundled` is the copy in the package. */
export function engineAt(name: string, bundled: () => URL): string {
  return base ? new URL(`${name}_bg.wasm`, new URL(base, location.href)).href : bundled().href;
}
