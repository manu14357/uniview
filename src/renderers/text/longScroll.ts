/**
 * Scrolling through more text than an element can be high. Browsers stop at
 * 17 to 33 million pixels, about a million lines. Beyond that the element stays
 * at a height they all allow, and its scroll bar stands for the whole text.
 */

/** Highest element, in pixels. */
export const MAX_HEIGHT = 15_000_000;

export interface ScrollSpan {
  /** Height of all the text. */
  total: number;
  /** Height of the part in view. */
  view: number;
}

/** Where the element is scrolled to when the text is at `top`. */
export function toBar(top: number, { total, view }: ScrollSpan): number {
  if (total <= MAX_HEIGHT) return top;
  return (top / (total - view)) * (MAX_HEIGHT - view);
}

/**
 * Where the text is after the element was scrolled to `bar`. Small steps, of a
 * wheel or a key, move the text by as much; a step of more than the view is
 * the scroll bar being dragged, or a jump to an end.
 */
export function scrolled(before: { bar: number; top: number }, bar: number, span: ScrollSpan): number {
  const { total, view } = span;
  if (total <= MAX_HEIGHT) return bar;
  const end = total - view;
  const barEnd = MAX_HEIGHT - view;
  if (bar <= 0) return 0;
  if (bar >= barEnd - 1) return end;
  const step = bar - before.bar;
  if (Math.abs(step) > view) return (bar / barEnd) * end;
  return Math.max(0, Math.min(end, before.top + step));
}
