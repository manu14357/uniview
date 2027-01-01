import { cellsInBox, type Box, type Layout } from './layout';

/** A hand is never quite still: so little is a click. */
const LEAST = 4;
/** Each step of the scrolling beyond the edge, for each pixel that the pointer is beyond it. */
const PACE = 0.25;
const FASTEST = 60;

interface Parts {
  /** What is scrolled, what moves in it, and the box that is drawn. */
  box: HTMLElement;
  sheet: HTMLElement;
  mark: HTMLElement;
  /** Headings cover so much at the top. */
  headHeight: number;
  layout: () => Layout;
  onChange: (cells: number[]) => void;
  /** Not called when the pointer was only pressed. */
  onEnd: () => void;
}

const beyond = (at: number, least: number, most: number) => Math.max(-FASTEST, Math.min(FASTEST, (at < least ? at - least : at > most ? at - most : 0) * PACE));

/**
 * Draws a box from where the pointer was pressed, and tells which cells it touches. It draws by itself and not by
 * React: only what is selected changes the page.
 */
export function drawBand(event: PointerEvent, { box, sheet, mark, headHeight, layout, onChange, onEnd }: Parts): void {
  const pointer = { x: event.clientX, y: event.clientY };
  const { pointerId } = event;
  const placeIn = () => {
    const { left, top } = sheet.getBoundingClientRect();
    return { x: pointer.x - left, y: pointer.y - top };
  };
  const start = placeIn();
  let isDrawn = false;
  let frame = 0;
  let told = '';

  const draw = () => {
    frame = 0;
    const view = box.getBoundingClientRect();
    const right = beyond(pointer.x, view.left, view.left + box.clientWidth);
    const down = beyond(pointer.y, view.top + headHeight, view.top + box.clientHeight);
    const before = [box.scrollLeft, box.scrollTop];
    if (right || down) box.scrollBy(right, down);
    const hasMoved = box.scrollLeft !== before[0] || box.scrollTop !== before[1];

    const end = placeIn();
    const within = (at: number, most: number) => Math.min(Math.max(at, 0), most);
    const [x1, x2] = [within(start.x, sheet.clientWidth), within(end.x, sheet.clientWidth)];
    const [y1, y2] = [within(start.y, sheet.clientHeight), within(end.y, sheet.clientHeight)];
    const drawn: Box = { left: Math.min(x1, x2), top: Math.min(y1, y2), width: Math.abs(x2 - x1), height: Math.abs(y2 - y1) };
    mark.hidden = false;
    mark.style.transform = `translate(${drawn.left}px, ${drawn.top}px)`;
    mark.style.width = `${drawn.width}px`;
    mark.style.height = `${drawn.height}px`;

    const cells = cellsInBox(layout(), drawn);
    const now = `${cells.length} ${cells[0]} ${cells.at(-1)}`;
    if (now !== told) {
      told = now;
      onChange(cells);
    }
    if (hasMoved) frame = requestAnimationFrame(draw);
  };
  const move = (moved: PointerEvent) => {
    if (moved.pointerId !== pointerId) return;
    pointer.x = moved.clientX;
    pointer.y = moved.clientY;
    if (!isDrawn) {
      if (Math.hypot(pointer.x - event.clientX, pointer.y - event.clientY) < LEAST) return;
      isDrawn = true;
      // From now on it is followed outside of the window too. Before that a click would miss what is below it.
      if (box.isConnected) box.setPointerCapture(pointerId);
    }
    frame ||= requestAnimationFrame(draw);
  };
  const end = (ended: PointerEvent) => {
    if (ended.pointerId !== pointerId) return;
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', end);
    window.removeEventListener('pointercancel', end);
    cancelAnimationFrame(frame);
    if (!isDrawn) return;
    // What the last move reached before its picture was drawn.
    if (frame && ended.type === 'pointerup') draw();
    cancelAnimationFrame(frame);
    mark.hidden = true;
    onEnd();
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', end);
  window.addEventListener('pointercancel', end);
}
