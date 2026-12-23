import { useRef, useState, type MouseEvent, type PointerEvent, type RefObject } from 'react';
import { ChevronRightIcon, HomeIcon } from '../../../ui/icons';
import { cameraBasis, viewFrom, type Vec3 } from './camera';

/** One press of an arrow. */
export const TURN_STEP = Math.PI / 8;
const CLICK_DISTANCE = 3;

/** The sides with Z up: their name, where they show to, and where their right and lower edges are. */
const SIDES: [name: string, normal: Vec3, right: Vec3, down: Vec3][] = [
  ['Front', [0, -1, 0], [1, 0, 0], [0, 0, -1]],
  ['Back', [0, 1, 0], [-1, 0, 0], [0, 0, -1]],
  ['Right', [1, 0, 0], [0, 1, 0], [0, 0, -1]],
  ['Left', [-1, 0, 0], [0, -1, 0], [0, 0, -1]],
  ['Top', [0, 0, 1], [1, 0, 0], [0, -1, 0]],
  ['Bottom', [0, 0, -1], [1, 0, 0], [0, 1, 0]],
];

/** The style sheet says how long a side is: that depends on the size of the view. */
const placeOf = (normal: Vec3, right: Vec3, down: Vec3) =>
  `matrix3d(${[...right, 0, ...down, 0, ...normal, 0, 0, 0, 0, 1].join()}) translateZ(calc(var(--uv-cube-side) / 2))`;

/** How the cube stands when the model is seen from there. */
export function cubeTransform(yaw: number, pitch: number): string {
  const { right, up, back } = cameraBasis(yaw, pitch, false);
  const columns = [0, 1, 2].flatMap((k) => [right[k], -up[k], back[k], 0]);
  return `matrix3d(${[...columns, 0, 0, 0, 1].map((v) => Number(v.toFixed(5))).join()})`;
}

/** Near an edge or a corner of a side, one looks from between the sides. */
const third = (share: number) => (share < 0.25 ? -1 : share > 0.75 ? 1 : 0);

interface ViewCubeProps {
  /** The cube itself. Its {@link cubeTransform} is set without a render, in each picture of a movement. */
  boxRef: RefObject<HTMLDivElement>;
  /** Goes to a view. */
  onLook: (yaw: number, pitch: number) => void;
  /** Goes back to the first view. */
  onHome: () => void;
  /** The cube is dragged, in CSS pixels. */
  onDrag: (dx: number, dy: number) => void;
  /** Turns by an angle in radians. */
  onStep: (right: number, up: number) => void;
}

/** A cube that turns with the model: its sides, edges and corners lead to views, and it can be dragged. */
export function ViewCube({ boxRef, onLook, onHome, onDrag, onStep }: ViewCubeProps) {
  const drag = useRef<{ x: number; y: number } | null>(null);
  const wasDragged = useRef(false);
  /** The part of a side that is under the pointer. */
  const [near, setNear] = useState<{ side: string; x: number; y: number } | null>(null);

  const onMove = (event: PointerEvent) => {
    const from = drag.current;
    if (!from) return;
    const [dx, dy] = [event.clientX - from.x, event.clientY - from.y];
    if (!wasDragged.current && Math.hypot(dx, dy) < CLICK_DISTANCE) return;
    if (!wasDragged.current) event.currentTarget.setPointerCapture(event.pointerId);
    wasDragged.current = true;
    drag.current = { x: event.clientX, y: event.clientY };
    setNear(null);
    onDrag(dx, dy);
  };
  const placeIn = ({ currentTarget, nativeEvent }: MouseEvent<HTMLElement>) => ({
    x: third(nativeEvent.offsetX / currentTarget.offsetWidth),
    y: third(nativeEvent.offsetY / currentTarget.offsetHeight),
  });

  const arrows: [name: string, right: number, up: number][] = [
    ['up', 0, 1],
    ['right', 1, 0],
    ['down', 0, -1],
    ['left', -1, 0],
  ];
  return (
    <div className="uv-view-cube" role="group" aria-label="Turn the model">
      <div
        className="uv-view-cube-stage"
        onPointerDown={(event) => {
          drag.current = { x: event.clientX, y: event.clientY };
          wasDragged.current = false;
        }}
        onPointerMove={onMove}
        onPointerUp={() => (drag.current = null)}
        onPointerCancel={() => (drag.current = null)}
        onPointerLeave={() => setNear(null)}
      >
        <div ref={boxRef} className="uv-view-cube-box">
          {SIDES.map(([name, normal, right, down]) => (
            <button
              key={name}
              type="button"
              className="uv-view-cube-side"
              aria-label={`${name} view`}
              style={{ transform: placeOf(normal, right, down) }}
              onPointerMove={(event) => {
                if (!drag.current) setNear({ side: name, ...placeIn(event) });
              }}
              onClick={(event) => {
                const isKey = event.detail === 0; // which has no place on the side
                if (wasDragged.current && !isKey) return;
                const { x, y } = isKey ? { x: 0, y: 0 } : placeIn(event);
                onLook(...viewFrom(normal.map((v, k) => v + right[k] * x + down[k] * y) as Vec3));
              }}
            >
              {name}
              {near?.side === name && (
                <span
                  className="uv-view-cube-near"
                  style={{
                    inset: [near.y > 0 ? 75 : near.y < 0 ? 0 : 25, near.x > 0 ? 0 : near.x < 0 ? 75 : 25, near.y < 0 ? 75 : near.y > 0 ? 0 : 25, near.x < 0 ? 0 : near.x > 0 ? 75 : 25]
                      .map((share) => `${share}%`)
                      .join(' '),
                  }}
                />
              )}
            </button>
          ))}
        </div>
      </div>
      {arrows.map(([name, right, up]) => (
        <button
          key={name}
          type="button"
          className={`uv-view-cube-arrow uv-view-cube-${name}`}
          aria-label={`Turn ${name}`}
          title={`Turn ${name}`}
          onClick={() => onStep(-right * TURN_STEP, -up * TURN_STEP)}
        >
          <ChevronRightIcon size={14} />
        </button>
      ))}
      <button type="button" className="uv-view-cube-home" aria-label="First view" title="First view" onClick={onHome}>
        <HomeIcon size={14} />
      </button>
    </div>
  );
}
