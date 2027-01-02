import { plural } from '../state/formats';
import type { Point } from '../types';
import { lastName } from './address';
import './remote.css';

/** What a drag of the system tells, too. */
export type DragTold = { type: 'leave' } | { type: 'over' | 'drop'; paths: string[]; at: Point };

let hear: ((told: DragTold) => void) | null = null;

/** The window hears where files of servers and phones are dragged. Gives how to end that. */
export function onFarDrag(listener: (told: DragTold) => void): () => void {
  hear = listener;
  return () => {
    if (hear === listener) hear = null;
  };
}

/**
 * Files that are not on a drive cannot go to other programs, so they are only dragged inside of this window.
 * `onEnd` is called when they are let go.
 */
export function dragFar(paths: string[], onEnd: () => void) {
  const chip = document.createElement('div');
  chip.className = 'remote-drag';
  chip.textContent = paths.length === 1 ? lastName(paths[0]) : plural(paths.length, 'item');
  let isShown = false;
  const at = (event: MouseEvent): Point => ({ x: event.clientX, y: event.clientY });

  const stop = (told: DragTold) => {
    window.removeEventListener('mousemove', onMove, true);
    window.removeEventListener('mouseup', onUp, true);
    window.removeEventListener('keydown', onKey, true);
    window.removeEventListener('blur', onLeave);
    chip.remove();
    hear?.(told);
    onEnd();
  };
  const onMove = (event: MouseEvent) => {
    // It was let go outside of the window.
    if (event.buttons === 0) return stop({ type: 'leave' });
    if (!isShown) document.body.append(chip);
    isShown = true;
    chip.style.transform = `translate(${event.clientX + 14}px, ${event.clientY + 12}px)`;
    hear?.({ type: 'over', paths, at: at(event) });
  };
  const onUp = (event: MouseEvent) => stop({ type: 'drop', paths, at: at(event) });
  const onLeave = () => stop({ type: 'leave' });
  const onKey = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    onLeave();
  };
  window.addEventListener('mousemove', onMove, true);
  window.addEventListener('mouseup', onUp, true);
  window.addEventListener('keydown', onKey, true);
  window.addEventListener('blur', onLeave);
}
