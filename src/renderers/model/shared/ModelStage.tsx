import { useEffect, useImperativeHandle, useRef, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import type { ModelView } from './ModelView';
import { cubeTransform, TURN_STEP, ViewCube } from './ViewCube';

/** What a stage shows of its view. The view tells it while it moves. */
export interface StageHandle {
  turn: (yaw: number, pitch: number) => void;
  pivot: (at: { x: number; y: number } | null) => void;
}

interface ModelStageProps {
  hostRef: RefObject<HTMLDivElement>;
  viewRef: RefObject<ModelView | null>;
  stageRef: RefObject<StageHandle>;
  label: string;
  /** Shows the cube to turn the model with. */
  hasCube: boolean;
  onEscape: () => void;
  /** The F key: brings the selected part to the middle. */
  onFind?: () => void;
  children?: ReactNode;
}

/** The place of a 3D view, with the ways to turn it: a cube, arrow keys, and a mark at the point it turns around. */
export function ModelStage({ hostRef, viewRef, stageRef, label, hasCube, onEscape, onFind, children }: ModelStageProps) {
  const cube = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLDivElement>(null);
  useImperativeHandle(
    stageRef,
    () => ({
      turn: (yaw, pitch) => {
        if (cube.current) cube.current.style.transform = cubeTransform(yaw, pitch);
      },
      pivot: (at) => {
        if (!mark.current) return;
        mark.current.hidden = !at;
        if (at) mark.current.style.transform = `translate(${at.x}px, ${at.y}px)`;
      },
    }),
    [],
  );
  useEffect(() => {
    const view = viewRef.current;
    if (hasCube && view && cube.current) cube.current.style.transform = cubeTransform(...view.direction);
  }, [hasCube, viewRef]);

  const onKeyDown = (event: KeyboardEvent) => {
    const view = viewRef.current;
    if (!view || event.ctrlKey || event.metaKey || event.altKey) return;
    const arrows: Record<string, [number, number]> = {
      ArrowLeft: [-1, 0],
      ArrowRight: [1, 0],
      ArrowUp: [0, 1],
      ArrowDown: [0, -1],
    };
    if (event.key in arrows) {
      const [right, up] = arrows[event.key];
      if (event.shiftKey) view.panBy(-right * 40, up * 40);
      else view.turnTo(-right * TURN_STEP, -up * TURN_STEP);
    } else if (event.key === 'Home') view.setView('Isometric');
    else if (event.key === 'Escape') onEscape();
    else if (event.key.toLowerCase() === 'f' && onFind) onFind();
    else return;
    event.preventDefault();
  };

  return (
    <>
      <div
        ref={hostRef}
        className="uv-cad-host uv-model-host"
        tabIndex={0}
        role="group"
        aria-label={`${label}. The arrow keys turn it, with Shift they move it.`}
        onKeyDown={onKeyDown}
      >
        <div ref={mark} className="uv-model-pivot" hidden />
      </div>
      {hasCube && (
        <ViewCube
          boxRef={cube}
          onLook={(yaw, pitch) => viewRef.current?.lookFrom(yaw, pitch)}
          onHome={() => viewRef.current?.setView('Isometric')}
          onDrag={(dx, dy) => viewRef.current?.turnBy(dx, dy)}
          onStep={(right, up) => viewRef.current?.turnTo(right, up)}
        />
      )}
      {children}
    </>
  );
}
