/**
 * Characters drawn with the fonts of the computer. A PDF can name a font
 * without bringing it; the engine has substitutes for Latin text only, and
 * asks here for the others, such as Chinese, Japanese or Cyrillic ones.
 */

/** How the font looks that is not in the file; see `system_glyph` in the engine. */
const BOLD = 1;
const ITALIC = 2;
const SERIF = 4;
const MONOSPACE = 8;

/** Fonts with the letter forms of a language, for Windows, macOS, Android and Linux. */
const FAMILIES: Record<string, { sans: string; serif: string }> = {
  ja: {
    sans: '"Yu Gothic", "Hiragino Sans", "Meiryo", "Noto Sans CJK JP", "Noto Sans JP"',
    serif: '"Yu Mincho", "Hiragino Mincho ProN", "MS Mincho", "Noto Serif CJK JP", "Noto Serif JP"',
  },
  'zh-Hans': {
    sans: '"Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", "Noto Sans SC", "SimHei"',
    serif: '"SimSun", "Songti SC", "Noto Serif CJK SC", "Noto Serif SC"',
  },
  'zh-Hant': {
    sans: '"Microsoft JhengHei", "PingFang TC", "Noto Sans CJK TC", "Noto Sans TC"',
    serif: '"PMingLiU", "MingLiU", "Songti TC", "Noto Serif CJK TC", "Noto Serif TC"',
  },
  ko: {
    sans: '"Malgun Gothic", "Apple SD Gothic Neo", "Noto Sans CJK KR", "Noto Sans KR"',
    serif: '"Batang", "AppleMyungjo", "Noto Serif CJK KR", "Noto Serif KR"',
  },
};

/** The size the characters are set in; the matrix makes them as large as they are shown. */
const FONT_SIZE = 100;
/** Larger glyphs are cut off: text of this size is wider than a screen. */
const MAX_SIDE = 2048;

function fontOf(style: number, language: string): string {
  const generic = style & MONOSPACE ? 'monospace' : style & SERIF ? 'serif' : 'sans-serif';
  const families = FAMILIES[language]?.[style & SERIF ? 'serif' : 'sans'];
  const look = `${style & ITALIC ? 'italic' : 'normal'} ${style & BOLD ? 'bold' : 'normal'}`;
  return `${look} ${FONT_SIZE}px ${families ? `${families}, ` : ''}${generic}`;
}

let context: OffscreenCanvasRenderingContext2D | null | undefined;

/** A canvas of at least this size, with nothing on it. */
function emptyCanvas(width: number, height: number): OffscreenCanvasRenderingContext2D | null {
  if (context === undefined) {
    // Not every browser has one in a worker; then these characters stay empty.
    const canvas = typeof OffscreenCanvas === 'undefined' ? null : new OffscreenCanvas(256, 256);
    context = canvas?.getContext('2d', { willReadFrequently: true }) ?? null;
  }
  if (!context) return null;
  const { canvas } = context;
  if (canvas.width < width || canvas.height < height) {
    canvas.width = Math.max(canvas.width, width);
    canvas.height = Math.max(canvas.height, height);
  }
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.clearRect(0, 0, width, height);
  return context;
}

/**
 * Draw a character. The matrix `a` to `f` leads from 1/1000 of the font size, with
 * y upwards, to pixels; `advance` is the width of the character in the file, or 0.
 * Returns left, top, width and height as 32-bit numbers, and then one byte for
 * every pixel; or nothing when it can't draw.
 */
export function systemGlyph(
  text: string,
  style: number,
  language: string,
  advance: number,
  matrix: Float64Array,
): Uint8Array | undefined {
  const canvas = emptyCanvas(1, 1);
  if (!canvas) return undefined;
  const [a, b, c, d, e, f] = matrix;
  canvas.font = fontOf(style, language);
  const size = canvas.measureText(text);
  const unit = 1000 / FONT_SIZE;
  // Another font has other widths; the character must not run into the next one.
  const wanted = advance / unit / size.width;
  const stretch = advance > 0 && size.width > 0 ? Math.min(1.5, Math.max(0.5, wanted)) : 1;
  const [left, right] = [-size.actualBoundingBoxLeft * stretch * unit, size.actualBoundingBoxRight * stretch * unit];
  const [top, bottom] = [size.actualBoundingBoxAscent * unit, -size.actualBoundingBoxDescent * unit];
  const xs = [a * left + c * top, a * left + c * bottom, a * right + c * top, a * right + c * bottom];
  const ys = [b * left + d * top, b * left + d * bottom, b * right + d * top, b * right + d * bottom];
  // One pixel more on every side, for smooth edges.
  const x = Math.floor(Math.min(...xs) + e) - 1;
  const y = Math.floor(Math.min(...ys) + f) - 1;
  const width = Math.min(MAX_SIDE, Math.ceil(Math.max(...xs) + e) + 1 - x);
  const height = Math.min(MAX_SIDE, Math.ceil(Math.max(...ys) + f) + 1 - y);
  if (!(width > 0 && height > 0)) return undefined;

  emptyCanvas(width, height);
  canvas.font = fontOf(style, language); // lost when the canvas got larger
  canvas.setTransform(a * unit * stretch, b * unit * stretch, -c * unit, -d * unit, e - x, f - y);
  canvas.fillText(text, 0, 0);
  const pixels = canvas.getImageData(0, 0, width, height).data;
  const picture = new Uint8Array(16 + width * height);
  new Int32Array(picture.buffer, 0, 4).set([x, y, width, height]);
  for (let i = 0; i < width * height; i++) picture[16 + i] = pixels[i * 4 + 3];
  return picture;
}
