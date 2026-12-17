import { useEffect, useMemo, useRef, useState } from 'react';
import { usePublishControls } from '../../../core/controls';
import { useLatest } from '../../../core/hooks';
import type { RendererProps } from '../../../core/types';
import { CubeIcon, EdgesIcon, PartsIcon } from '../../../ui/icons';
import { LoadingPanel } from '../../../ui/Panels';
import { ToolButton } from '../../../ui/Toolbar';
import { engineFor } from '../formats';
import { STANDARD_VIEWS, type StandardView } from './camera';
import { openModel } from './modelClient';
import { ModelView } from './ModelView';
import { modelPalette } from './palette';
import { selectedNodes, shownNodes } from './parts';
import { PartsPanel } from './PartsPanel';
import type { ModelInfo } from './protocol';

function formatLength(value: number): string {
  return value.toLocaleString(undefined, { maximumFractionDigits: value >= 100 ? 1 : 2 });
}

export default function ModelRenderer({ data, fileName, format, theme, onReady, onFail }: RendererProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<ModelView | null>(null);
  const [info, setInfo] = useState<ModelInfo | null>(null);
  const [zoom, setZoom] = useState(1);
  const [hidden, setHidden] = useState<ReadonlySet<number>>(new Set());
  const [selected, setSelected] = useState<number | null>(null);
  const [edges, setEdges] = useState(true);
  const [partsOpen, setPartsOpen] = useState(false);
  const [viewsOpen, setViewsOpen] = useState(false);
  const callbacks = useLatest({ onReady, onFail });
  const themeRef = useLatest(theme);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let cancelled = false;
    // Before the GL view, which can wait for the GPU: the worker reads meanwhile.
    const opening = openModel(engineFor(format, data), fileName, data.slice(0));
    let view: ModelView;
    try {
      view = new ModelView(host, modelPalette(themeRef.current), { onZoom: setZoom, onPick: setSelected });
    } catch (cause) {
      opening.catch(() => undefined);
      callbacks.current.onFail({
        code: 'WEBGL_UNAVAILABLE',
        message: 'This model needs WebGL2, which is turned off or not supported in this browser.',
        format,
        cause,
      });
      return;
    }
    viewRef.current = view;
    opening.then(
      ({ scene }) => {
        if (cancelled) return;
        view.setScene(scene);
        const { nodes, version } = scene.info;
        setHidden(new Set(nodes.flatMap((node, i) => (node.hidden ? [i] : []))));
        setInfo(scene.info);
        callbacks.current.onReady({ pageCount: 1, version });
      },
      (cause) => {
        if (cancelled) return;
        const message = cause instanceof Error ? cause.message : 'The model could not be read.';
        callbacks.current.onFail({ code: 'PARSE_FAILED', message, format, cause });
      },
    );
    return () => {
      cancelled = true;
      view.destroy();
      viewRef.current = null;
    };
  }, [data, fileName, format, callbacks, themeRef]);

  useEffect(() => viewRef.current?.setPalette(modelPalette(theme)), [theme]);
  useEffect(() => viewRef.current?.setEdges(edges), [edges]);
  useEffect(() => {
    if (!info) return;
    const shown = shownNodes(info.nodes, hidden);
    const marked = selectedNodes(info.nodes, selected);
    viewRef.current?.setParts(
      (node) => shown[node],
      (node) => marked[node],
    );
  }, [info, hidden, selected]);

  const toggle = (node: number) =>
    setHidden((previous) => {
      const next = new Set(previous);
      if (!next.delete(node)) next.add(node);
      return next;
    });
  const showAll = (visible: boolean) =>
    setHidden(new Set(visible ? [] : info?.nodes.flatMap((node, i) => (node.parent === undefined ? [i] : []))));

  usePublishControls(
    info
      ? {
          zoom,
          zoomIn: () => viewRef.current?.zoomBy(1.25),
          zoomOut: () => viewRef.current?.zoomBy(0.8),
          fit: () => viewRef.current?.fit(),
          fitLabel: 'Fit model',
          tools: (
            <>
              <ToolButton label="Parts" active={partsOpen} onClick={() => setPartsOpen((v) => !v)}>
                <PartsIcon />
              </ToolButton>
              <ToolButton label="Edges" active={edges} onClick={() => setEdges((v) => !v)}>
                <EdgesIcon />
              </ToolButton>
              <ToolButton label="Standard views" active={viewsOpen} onClick={() => setViewsOpen((v) => !v)}>
                <CubeIcon />
              </ToolButton>
            </>
          ),
        }
      : {},
  );

  const facts = useMemo(() => {
    if (!info) return null;
    const [x0, y0, z0, x1, y1, z1] = info.bounds;
    const missing = info.nodes.filter((node) => node.missing).length;
    const notes = [...info.notes];
    if (missing > 0) notes.unshift(`${missing.toLocaleString()} ${missing === 1 ? 'part is' : 'parts are'} in files that are not loaded.`);
    return { size: [x1 - x0, y1 - y0, z1 - z0].map(formatLength).join(' × '), notes };
  }, [info]);
  const selectedName = selected !== null ? info?.nodes[selected]?.name : undefined;

  return (
    <div className="uv-cad">
      <div className="uv-cad-main">
        <div ref={hostRef} className="uv-cad-host" />
        {!info && (
          <div className="uv-overlay">
            <LoadingPanel label="Reading model…" detail={fileName} />
          </div>
        )}
        {viewsOpen && info && (
          <div className="uv-popover uv-model-views" role="dialog" aria-label="Standard views">
            {(Object.keys(STANDARD_VIEWS) as StandardView[]).map((name) => (
              <button
                key={name}
                type="button"
                className="uv-menu-item"
                onClick={() => {
                  viewRef.current?.setView(name);
                  setViewsOpen(false);
                }}
              >
                <span className="uv-menu-label">{name}</span>
              </button>
            ))}
          </div>
        )}
        {partsOpen && info && (
          <PartsPanel
            nodes={info.nodes}
            hidden={hidden}
            selected={selected}
            onSelect={setSelected}
            onToggle={toggle}
            onAll={showAll}
            onClose={() => setPartsOpen(false)}
          />
        )}
      </div>
      <div className="uv-statusbar">
        <div className="uv-model-notes" title={facts?.notes.join('\n')}>
          {selectedName ?? facts?.notes[0]}
        </div>
        <div className="uv-status-info">
          {facts && (
            <span className="uv-coords" title="Size of the model in millimetres">
              {facts.size} mm
            </span>
          )}
        </div>
      </div>
    </div>
  );
}
