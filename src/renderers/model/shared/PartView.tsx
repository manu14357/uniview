import { lazy, Suspense, useEffect, useRef, useState, type RefObject } from 'react';
import { useLatest } from '../../../core/hooks';
import { CloseIcon, FitIcon, LocateIcon, OuterIcon } from '../../../ui/icons';
import { ToolButton } from '../../../ui/Toolbar';
import { formatLength } from './lengths';
import type { MeasureHandle } from './measure/MeasureLayer';
import { ModelStage, type StageHandle } from './ModelStage';
import { ModelView } from './ModelView';
import { modelPalette } from './palette';
import { selectedNodes } from './parts';
import type { ModelScene } from './protocol';

const MeasureLayer = lazy(() => import('./measure/MeasureLayer'));
/** All of it: the scene only has the part. */
const isAny = () => true;

interface PartViewProps {
  /** The view of the whole model. */
  mainRef: RefObject<ModelView | null>;
  /** Only the part; see `partScene`. */
  scene: ModelScene;
  node: number;
  /** The one in it that was shown before: it is marked. */
  inner: number | null;
  theme: 'light' | 'dark';
  edges: boolean;
  /** The part is measured. */
  measureRef?: RefObject<MeasureHandle>;
  /** The Escape key while it is. */
  onEscape: () => void;
  /** A part in this one was clicked. */
  onPick: (node: number) => void;
  /** Shows the assembly that this is in. */
  onOuter: () => void;
  /** Shows where it is in the whole model. */
  onFind: () => void;
  onClose: () => void;
}

/** The selected part alone, in a panel of its own. */
export function PartView({ mainRef, scene, node, inner, theme, edges, measureRef, onEscape, onPick, onOuter, onFind, onClose }: PartViewProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<ModelView | null>(null);
  /** The view, once it has the scene. */
  const [ready, setReady] = useState<ModelView | null>(null);
  const stageRef = useRef<StageHandle>(null);
  const shown = useRef<number | null>(null);
  const latest = useLatest({ theme, edges, onPick });
  const name = scene.info.nodes[node].name || '(unnamed)';
  const [x0, y0, z0, x1, y1, z1] = scene.info.bounds;

  useEffect(() => {
    const view = new ModelView(
      hostRef.current!,
      modelPalette(latest.current.theme),
      {
        onPick: (picked) => picked !== null && latest.current.onPick(picked),
        onTurn: (yaw, pitch) => stageRef.current?.turn(yaw, pitch),
        onPivot: (at) => stageRef.current?.pivot(at),
      },
      mainRef.current,
    );
    viewRef.current = view;
    return () => {
      view.destroy();
      setReady(null);
      viewRef.current = null;
      shown.current = null;
    };
  }, [latest, mainRef]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    // A model that is still loading gives the same part again.
    if (shown.current === node) view.growScene(scene);
    else view.setScene(scene, shown.current === null ? mainRef.current?.direction : view.direction);
    shown.current = node;
    view.setEdges(latest.current.edges);
    view.finishScene();
    setReady(view);
  }, [scene, node, latest, mainRef]);
  useEffect(() => {
    const marked = selectedNodes(scene.info.nodes, inner);
    viewRef.current?.setParts(
      () => true,
      (at) => marked[at],
    );
  }, [scene, inner]);
  useEffect(() => viewRef.current?.setPalette(modelPalette(theme)), [theme]);
  useEffect(() => viewRef.current?.setEdges(edges), [edges]);

  return (
    <section className="uv-part-view" aria-label={`Selected part: ${name}`}>
      <div className="uv-part-view-header">
        <span className="uv-part-view-name" title={name}>
          {name}
        </span>
        <span className="uv-part-view-size" title="Size of the part in millimetres">
          {[x1 - x0, y1 - y0, z1 - z0].map(formatLength).join(' × ')} mm
        </span>
        <span className="uv-part-view-tools">
          <ToolButton label="Show the assembly it is in" onClick={onOuter}>
            <OuterIcon />
          </ToolButton>
          <ToolButton label="Find it in the model" onClick={onFind}>
            <LocateIcon />
          </ToolButton>
          <ToolButton label="Fit part" onClick={() => viewRef.current?.showAll()}>
            <FitIcon />
          </ToolButton>
          <ToolButton label="Close part" onClick={onClose}>
            <CloseIcon />
          </ToolButton>
        </span>
      </div>
      <div className="uv-part-view-main">
        <ModelStage
          hostRef={hostRef}
          viewRef={viewRef}
          stageRef={stageRef}
          label={`Part ${name}`}
          hasCube
          onEscape={measureRef ? onEscape : onClose}
          onFind={onFind}
        >
          {measureRef && ready && (
            <Suspense>
              <MeasureLayer view={ready} scene={scene} isShown={isAny} handleRef={measureRef} />
            </Suspense>
          )}
        </ModelStage>
      </div>
    </section>
  );
}
