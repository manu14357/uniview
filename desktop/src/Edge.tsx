import type { PointerEvent } from 'react';

interface EdgeProps {
  label: string;
  isDown?: boolean;
  /** How far the pointer went since the drag began, in pixels. */
  onMove: (by: number) => void;
  onStart: () => void;
}

/** The line between two parts of the window, to give one of them more room. */
export function Edge({ label, isDown = false, onStart, onMove }: EdgeProps) {
  const begin = (event: PointerEvent<HTMLDivElement>) => {
    const element = event.currentTarget;
    const from = isDown ? event.clientY : event.clientX;
    element.setPointerCapture(event.pointerId);
    onStart();
    const move = (next: globalThis.PointerEvent) => onMove((isDown ? next.clientY : next.clientX) - from);
    element.addEventListener('pointermove', move);
    element.addEventListener('lostpointercapture', () => element.removeEventListener('pointermove', move), { once: true });
  };
  return (
    <div
      className={`edge ${isDown ? 'edge-down' : 'edge-across'}`}
      role="separator"
      tabIndex={0}
      aria-label={label}
      aria-orientation={isDown ? 'horizontal' : 'vertical'}
      onPointerDown={begin}
      onKeyDown={(event) => {
        const by = { ArrowLeft: -16, ArrowUp: -16, ArrowRight: 16, ArrowDown: 16 }[event.key];
        if (!by) return;
        event.preventDefault();
        event.stopPropagation();
        onStart();
        onMove(by);
      }}
    />
  );
}
