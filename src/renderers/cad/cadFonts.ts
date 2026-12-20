import type { CadFontFile } from './protocol';

/** An AutoCAD shape font: the URL of an `.shx` file, or the file itself. */
export type CadFontSource = string | ArrayBuffer | Blob;

let sources: Record<string, string | Blob> = {};

/** The name of a font without its folder and `.shx`, in lower case, as the engine has it. */
function plainName(file: string): string {
  return file
    .replace(/^.*[\\/]/, '')
    .trim()
    .toLowerCase()
    .replace(/\.shx$/, '');
}

/**
 * Draw the text of DWG and DXF files with your own AutoCAD `.shx` fonts, by
 * file name: `setCadFonts({ 'romant.shx': '/fonts/romant.shx' })`. A URL is
 * loaded when a drawing asks for that font. Call it before drawings are
 * opened; `null` goes back to the built-in letters.
 */
export function setCadFonts(fonts: Record<string, CadFontSource> | null): void {
  sources = {};
  for (const [name, source] of Object.entries(fonts ?? {})) {
    // Blobs go to the worker without a copy.
    sources[plainName(name)] = source instanceof ArrayBuffer ? new Blob([source]) : source;
  }
}

/** The fonts for the worker, which has another base for relative URLs. */
export function cadFontFiles(): Record<string, CadFontFile> | undefined {
  const entries = Object.entries(sources);
  if (!entries.length) return undefined;
  return Object.fromEntries(
    entries.map(([name, source]) => [name, typeof source === 'string' ? new URL(source, location.href).href : source]),
  );
}

/** The part of a reader that takes fonts; SolidWorks drawings have none. */
export interface FontUser {
  /** Names of the fonts a drawing asks for, as a JSON array. */
  fonts?(): string;
  /** `false` for a file that is no shape font. */
  add_font?(name: string, bytes: Uint8Array): boolean;
}

/** A server that does not answer may not keep a drawing from being shown. */
const FONT_TIMEOUT_MS = 10_000;

const loaded = new Map<string, Promise<Uint8Array>>();

async function download(url: string): Promise<Uint8Array> {
  const response = await fetch(url, { signal: AbortSignal.timeout(FONT_TIMEOUT_MS) });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

async function bytesOf(file: CadFontFile): Promise<Uint8Array> {
  if (typeof file !== 'string') return new Uint8Array(await file.arrayBuffer());
  let bytes = loaded.get(file);
  if (!bytes) {
    bytes = download(file);
    loaded.set(file, bytes);
    bytes.catch(() => loaded.delete(file)); // a later drawing tries again
  }
  return bytes;
}

/** Give a drawing the fonts it asks for. One that fails keeps its stand-in. */
export async function addFonts(drawing: FontUser, files: Record<string, CadFontFile> | undefined): Promise<void> {
  if (!files || !drawing.fonts || !drawing.add_font) return;
  const names = (JSON.parse(drawing.fonts()) as string[]).filter((name) => Object.hasOwn(files, name));
  await Promise.all(
    names.map(async (name) => {
      try {
        const bytes = await bytesOf(files[name]);
        if (!drawing.add_font?.(name, bytes)) throw new Error('not an AutoCAD shape font');
      } catch (error) {
        if (error instanceof WebAssembly.RuntimeError) throw error;
        console.warn(`UniView: the font ${name}.shx was not used:`, error);
      }
    }),
  );
}
