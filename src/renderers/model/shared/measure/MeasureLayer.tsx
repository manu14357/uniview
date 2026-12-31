import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from 'react';
import type { ModelView } from '../ModelView';
import type { ModelScene } from '../protocol';
import { boxAround, roundsOf } from './automatic';
import { Sheet } from './drawing';
import { between, isSame, valuesOf, type Item, type Value } from './items';
import { Picker } from './pick';

export interface MeasureHandle {
  /** Forgets what was clicked. False when there was nothing. */
  clear: () => boolean;
}

interface MeasureLayerProps {
  view: ModelView;
  scene: ModelScene;
  /** The nodes that are measured from the start. */
  isShown: (node: number) => boolean;
  handleRef: Ref<MeasureHandle>;
}

const NAMES: Record<Item['kind'], string> = {
  point: 'Corner',
  line: 'Edge',
  circle: 'Circle',
  arc: 'Arc',
  curve: 'Curve',
  cylinder: 'Round face',
  sphere: 'Ball',
  plane: 'Flat face',
  surface: 'Face',
};

const Values = ({ values }: { values: readonly Value[] }) => (
  <dl>
    {values.map(({ name, text }) => (
      <div key={name}>
        <dt>{name}</dt>
        <dd>{text}</dd>
      </div>
    ))}
  </dl>
);

/**
 * The dimensions of a model, drawn over it: those of the whole and of its
 * main holes, and what is between two things that are clicked.
 */
export default function MeasureLayer({ view, scene, isShown, handleRef }: MeasureLayerProps) {
  const shapes = useRef<SVGSVGElement>(null);
  const labels = useRef<HTMLDivElement>(null);
  const [picks, setPicks] = useState<readonly Item[]>([]);
  const hover = useRef<Item | null>(null);
  const picker = useMemo(() => new Picker(view, scene), [view, scene]);
  const box = useMemo(() => boxAround(scene, isShown), [scene, isShown]);
  const rounds = useMemo(() => roundsOf(scene, isShown, picker.edgesOf), [scene, isShown, picker]);
  const draw = useCallback(() => {
    if (!shapes.current || !labels.current) return;
    const picture = new Sheet(view).draw({ box, rounds, picks, hover: hover.current });
    shapes.current.innerHTML = picture.shapes;
    labels.current.innerHTML = picture.labels;
  }, [view, box, rounds, picks]);

  useImperativeHandle(
    handleRef,
    () => ({
      clear: () => {
        setPicks([]);
        return picks.length > 0;
      },
    }),
    [picks],
  );
  useEffect(() => {
    hover.current = null;
    setPicks([]);
  }, [picker]);
  useEffect(() => {
    draw();
    return view.follow(draw);
  }, [view, draw]);
  useEffect(
    () =>
      view.takeClicks(({ x, y }) => {
        const item = picker.at(x, y);
        setPicks((now) => {
          if (!item) return [];
          // The same one again is not meant any more; a third one starts anew.
          if (now.some((other) => isSame(other, item))) return now.filter((other) => !isSame(other, item));
          return now.length === 1 ? [now[0], item] : [item];
        });
      }),
    [view, picker],
  );
  useEffect(() => {
    const { canvas } = view;
    let frame = 0;
    const show = (item: Item | null) => {
      if (item === hover.current) return;
      hover.current = item;
      draw();
    };
    const onMove = (event: PointerEvent) => {
      cancelAnimationFrame(frame);
      if (event.buttons || event.pointerType === 'touch') {
        show(null);
        return;
      }
      frame = requestAnimationFrame(() => {
        const rect = canvas.getBoundingClientRect();
        show(picker.at(event.clientX - rect.left, event.clientY - rect.top, true));
      });
    };
    const onLeave = () => {
      cancelAnimationFrame(frame);
      show(null);
    };
    canvas.classList.add('uv-measuring');
    canvas.addEventListener('pointermove', onMove);
    canvas.addEventListener('pointerleave', onLeave);
    return () => {
      cancelAnimationFrame(frame);
      canvas.classList.remove('uv-measuring');
      canvas.removeEventListener('pointermove', onMove);
      canvas.removeEventListener('pointerleave', onLeave);
    };
  }, [view, picker, draw]);

  return (
    <>
      <div className="uv-measure" aria-hidden="true">
        <svg ref={shapes} />
        <div ref={labels} />
      </div>
      <div className="uv-measure-panel" role="status" aria-label="Measurement">
        {picks.length === 0 && <p>Click an edge, a hole or a face to measure it.</p>}
        {picks.length === 1 && (
          <>
            <strong>{NAMES[picks[0].kind]}</strong>
            <Values values={valuesOf(picks[0])} />
            <p>Click a second one for the distance or the angle.</p>
          </>
        )}
        {picks.length === 2 && (
          <>
            <strong>
              {NAMES[picks[0].kind]} to {NAMES[picks[1].kind].toLowerCase()}
            </strong>
            <Values values={between(picks[0], picks[1]).values} />
          </>
        )}
        {picks.length > 0 && (
          <button type="button" className="uv-link" title="Clear (Esc)" onClick={() => setPicks([])}>
            Clear
          </button>
        )}
      </div>
    </>
  );
}
