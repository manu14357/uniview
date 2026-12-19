/** Size at which text is measured: large, so that the browser does not round. */
const SIZE = 1000;

/** Families for drawing and measuring must be given in the same way. */
export function cssFont(css: string, bold: boolean, italic: boolean, size: number): string {
  return `${italic ? 'italic ' : ''}${bold ? 'bold ' : ''}${size}px ${css}`;
}

/** Characters stand where the engine puts them: no kerning, no ligatures, as in Office. */
export function plainText(context: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D): void {
  context.fontKerning = 'none';
  context.textRendering = 'optimizeSpeed';
  context.textBaseline = 'alphabetic';
  context.textAlign = 'left';
}

/**
 * Measures text for the document engines, which cannot see the computer's
 * fonts. Give one to the engine when it starts; the engine remembers what it
 * asked for. Works in a worker and on a page.
 */
export class TextMeasurer {
  private context: OffscreenCanvasRenderingContext2D | null = null;
  private font = '';
  private segmenter: Intl.Segmenter | null = null;

  private use(css: string, bold: boolean, italic: boolean): OffscreenCanvasRenderingContext2D {
    const context = (this.context ??= new OffscreenCanvas(1, 1).getContext('2d')!);
    const font = cssFont(css, bold, italic, SIZE);
    if (font !== this.font) {
      context.font = this.font = font;
      plainText(context); // some browsers reset it with the font
    }
    return context;
  }

  /** Advances in em of texts separated by line ends. */
  advances(css: string, bold: boolean, italic: boolean, texts: string): Float32Array {
    const context = this.use(css, bold, italic);
    return Float32Array.from(texts.split('\n'), (text) => context.measureText(text).width / SIZE);
  }

  /** Ascent and descent in em. */
  lineMetrics(css: string, bold: boolean, italic: boolean): Float32Array {
    const { fontBoundingBoxAscent, fontBoundingBoxDescent } = this.use(css, bold, italic).measureText('x');
    return Float32Array.of(fontBoundingBoxAscent / SIZE, fontBoundingBoxDescent / SIZE);
  }

  /** Where words end in scripts that are written without spaces, in UTF-16 units. */
  wordEnds(text: string): Uint32Array {
    if (typeof Intl === 'undefined' || !('Segmenter' in Intl)) return new Uint32Array();
    this.segmenter ??= new Intl.Segmenter(undefined, { granularity: 'word' });
    return Uint32Array.from(this.segmenter.segment(text), ({ index, segment }) => index + segment.length);
  }
}
