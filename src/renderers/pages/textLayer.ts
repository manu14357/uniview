import type { PageText, TextRun } from './types';

/**
 * The layer is laid out this many times larger than the page and scaled down
 * again: browsers refuse very small font sizes.
 */
export const LAYER_SCALE = 4;

const MEASURED_SIZE = 100;
let measuring: CanvasRenderingContext2D | null | undefined;

/** Width of a text in the layer's font at a size of 1. */
function naturalWidth(text: string): number {
  measuring ??= document.createElement('canvas').getContext('2d');
  if (!measuring) return 0;
  measuring.font = `${MEASURED_SIZE}px sans-serif`;
  return measuring.measureText(text).width / MEASURED_SIZE;
}

const round = (value: number) => Math.round(value * 100) / 100;

function styleOf(run: TextRun, text: string): string {
  const size = run.height * LAYER_SCALE;
  const natural = naturalWidth(text) * size;
  const stretch = natural > 0 && run.width > 0 ? (run.width * LAYER_SCALE) / natural : 1;
  const transform = `${run.angle ? `rotate(${round(run.angle)}deg) ` : ''}scaleX(${Math.round(stretch * 1e4) / 1e4})`;
  return `left:${round(run.x * LAYER_SCALE)}px;top:${round(run.y * LAYER_SCALE)}px;font-size:${round(size)}px;transform:${transform}`;
}

/**
 * Transparent text over the drawn page, so that the browser can select and copy
 * it. Every run is stretched to the width it has on the page.
 */
export function fillTextLayer(layer: HTMLElement, { runs }: PageText): void {
  const content = document.createDocumentFragment();
  for (const run of runs) {
    const endsLine = run.text.endsWith('\n');
    const text = endsLine ? run.text.slice(0, -1) : run.text;
    if (text && [run.x, run.y, run.width, run.height].every(Number.isFinite) && run.height > 0) {
      const span = document.createElement('span');
      span.textContent = text;
      span.style.cssText = styleOf(run, text);
      if (run.rtl) span.dir = 'rtl';
      content.append(span);
    }
    if (endsLine) content.append(document.createElement('br'));
  }
  // Catches the pointer between the lines while selecting; see `guardSelection`.
  const end = document.createElement('div');
  end.className = 'uv-page-text-end';
  content.append(end);
  layer.replaceChildren(content);
}

/**
 * Between two lines there is nothing to select, and the browser then takes
 * everything up to the end of the page. While the pointer is down, a cover
 * placed right after the text that is being selected keeps the selection there.
 */
export function guardSelection(layer: HTMLElement): () => void {
  const onDown = () => layer.classList.add('uv-selecting');
  const onUp = () => {
    layer.classList.remove('uv-selecting');
    const end = layer.querySelector('.uv-page-text-end');
    if (end) layer.append(end);
  };
  const onChange = () => {
    if (!layer.classList.contains('uv-selecting')) return;
    const selection = document.getSelection();
    const focus = selection?.focusNode?.parentElement;
    const end = layer.querySelector('.uv-page-text-end');
    if (end && focus && focus !== layer && layer.contains(focus) && focus !== end && end.previousSibling !== focus) {
      focus.after(end);
    }
  };
  layer.addEventListener('pointerdown', onDown);
  document.addEventListener('pointerup', onUp);
  document.addEventListener('pointercancel', onUp);
  document.addEventListener('selectionchange', onChange);
  return () => {
    layer.removeEventListener('pointerdown', onDown);
    document.removeEventListener('pointerup', onUp);
    document.removeEventListener('pointercancel', onUp);
    document.removeEventListener('selectionchange', onChange);
  };
}
