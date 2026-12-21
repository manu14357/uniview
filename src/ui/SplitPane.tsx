import { useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { useIsNarrow } from '../core/hooks';

const LEAST = 0.15;
const STEP = 0.05;
/** Kept for the next file, until the page is closed. */
let lastShare = 0.5;

interface SplitPaneProps {
  first: ReactNode;
  /** Without it, the first panel has all the room. */
  second: ReactNode | null;
  /** What the edge between the panels is for, for those who cannot see it. */
  label: string;
}

/**
 * Two panels side by side with an edge that can be dragged, or moved with the
 * arrow keys. In a narrow viewer, one is above the other.
 */
export function SplitPane({ first, second, label }: SplitPaneProps) {
  const box = useRef<HTMLDivElement>(null);
  const isStacked = useIsNarrow(box, 640);
  const [share, setShare] = useState(lastShare);
  const [isDragged, setIsDragged] = useState(false);
  const change = (to: number) => {
    lastShare = Math.min(Math.max(to, LEAST), 1 - LEAST);
    setShare(lastShare);
  };

  const onPointerMove = (event: PointerEvent) => {
    if (!isDragged || !box.current) return;
    const { left, top, width, height } = box.current.getBoundingClientRect();
    change(isStacked ? (event.clientY - top) / height : (event.clientX - left) / width);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const steps: Record<string, number> = isStacked
      ? { ArrowUp: -STEP, ArrowDown: STEP }
      : { ArrowLeft: -STEP, ArrowRight: STEP };
    const to = event.key === 'Home' ? 0 : event.key === 'End' ? 1 : event.key in steps ? share + steps[event.key] : null;
    if (to === null) return;
    event.preventDefault();
    event.stopPropagation();
    change(to);
  };
  const grow = (part: number): CSSProperties => ({ flex: `${part} 1 0` });

  return (
    <div ref={box} className={`uv-split${isStacked ? ' uv-split-stacked' : ''}${isDragged ? ' uv-split-dragged' : ''}`}>
      <div className="uv-split-pane" style={grow(second ? share : 1)}>
        {first}
      </div>
      {second && (
        <>
          <div
            className="uv-split-edge"
            role="separator"
            tabIndex={0}
            aria-label={label}
            aria-orientation={isStacked ? 'horizontal' : 'vertical'}
            aria-valuenow={Math.round(share * 100)}
            aria-valuemin={LEAST * 100}
            aria-valuemax={(1 - LEAST) * 100}
            title="Drag to resize, double-click for equal halves"
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              event.currentTarget.setPointerCapture(event.pointerId);
              setIsDragged(true);
            }}
            onPointerMove={onPointerMove}
            onLostPointerCapture={() => setIsDragged(false)}
            onDoubleClick={() => change(0.5)}
            onKeyDown={onKeyDown}
          />
          <div className="uv-split-pane" style={grow(1 - share)}>
            {second}
          </div>
        </>
      )}
    </div>
  );
}
