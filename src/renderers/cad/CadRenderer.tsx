import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { CadExportFormat, CADLayer, RendererProps } from '../../core/types';
import { ExportIcon, LayersIcon } from '../../ui/icons';
import { ErrorPanel, LoadingPanel } from '../../ui/Panels';
import { ToolButton } from '../../ui/Toolbar';
import { downloadBlob, withExtension } from '../../utils/download';
import { CadDocumentHandle, takeCadRead } from './cadClient';
import { exportDrawing } from './cadExport';
import { CadView, type ViewState } from './CadView';
import { LayerPanel } from './LayerPanel';
import { cadPalette } from './palette';
import type { CadDrawingInfo, CadKind, CadScene } from './protocol';

type Stage = 'reading' | 'building' | 'ready';

/** How long geometry is built before the panel says so, in ms. Saying it takes a render. */
const ANNOUNCE_AFTER = 80;

function formatCoordinate(value: number): string {
  const abs = Math.abs(value);
  const digits = abs >= 1e5 ? 1 : abs >= 100 ? 2 : 3;
  return value.toFixed(digits);
}

export default function CadRenderer({ data, fileName, format, theme, onReady, onFail }: RendererProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<CadView | null>(null);
  const docRef = useRef<CadDocumentHandle | null>(null);
  /** Opens the drawing again after the engine stopped, perhaps because of another viewer's drawing. */
  const reopenRef = useRef<(() => Promise<CadDocumentHandle>) | null>(null);
  const [stage, setStage] = useState<Stage>('reading');
  const [info, setInfo] = useState<CadDrawingInfo | null>(null);
  const [layout, setLayout] = useState<string | null>(null);
  const [scene, setScene] = useState<CadScene | null>(null);
  const [view, setView] = useState<ViewState | null>(null);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [layersOpen, setLayersOpen] = useState(false);
  const [exportOpen, setExportOpen] = useState(false);
  const [exporting, setExporting] = useState<CadExportFormat | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [lineweights, setLineweights] = useState(true);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [compileError, setCompileError] = useState<string | null>(null);
  const callbacks = useLatest({ onReady, onFail });
  const hiddenRef = useLatest(hidden);
  const themeRef = useLatest(theme);

  // Create the GL view and open the drawing.
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let cancelled = false;
    const controller = new AbortController();
    // Before the GL view, which can wait for the GPU: the worker reads meanwhile.
    // UniView has usually started that when the file was picked.
    const kind = format as CadKind;
    const open = () => CadDocumentHandle.open(data.slice(0), kind, controller.signal);
    const opening = takeCadRead(data, kind) ?? open();
    reopenRef.current = open;
    let announce: ReturnType<typeof setTimeout> | undefined;
    let cadView: CadView;
    try {
      cadView = new CadView(host, cadPalette(themeRef.current, false));
    } catch (cause) {
      controller.abort();
      opening.then((doc) => doc.close(), () => undefined);
      callbacks.current.onFail({
        code: 'WEBGL_UNAVAILABLE',
        message: 'This drawing needs WebGL2, which is turned off or not supported in this browser.',
        format,
        cause,
      });
      return;
    }
    viewRef.current = cadView;
    const offView = cadView.onViewChange(setView);
    let cursorFrame = 0;
    let pendingCursor: { x: number; y: number } | null = null;
    const offCursor = cadView.onCursor((point) => {
      pendingCursor = point;
      if (!cursorFrame) {
        cursorFrame = requestAnimationFrame(() => {
          cursorFrame = 0;
          setCursor(pendingCursor);
        });
      }
    });

    (async () => {
      const doc = await opening;
      if (cancelled) {
        doc.close();
        return;
      }
      docRef.current = doc;
      const initialHidden = new Set(
        doc.info.layers.filter((l) => l.off || l.frozen).map((l) => l.name.toLowerCase()),
      );
      announce = setTimeout(() => {
        setInfo(doc.info);
        setStage('building');
      }, ANNOUNCE_AFTER);
      const compiled = await doc.firstScene.finally(() => clearTimeout(announce));
      if (cancelled) return;
      cadView.setPalette(cadPalette(themeRef.current, !!compiled.paper));
      cadView.setScene(compiled, (name) => !initialHidden.has(name.toLowerCase()));
      // At once: otherwise the loading panel covers the drawing for a frame.
      flushSync(() => {
        setHidden(initialHidden);
        setInfo(doc.info);
        setLayout(compiled.layout);
        setScene(compiled);
        setStage('ready');
      });
      const layers: CADLayer[] = doc.info.layers.map((l) => ({
        name: l.name,
        color: l.color,
        visible: !initialHidden.has(l.name.toLowerCase()),
      }));
      callbacks.current.onReady({
        pageCount: doc.info.layouts.length,
        pages: doc.info.layouts,
        layers,
        version: doc.info.version,
      });
    })().catch((cause) => {
      if (cancelled) return;
      callbacks.current.onFail({
        code: 'PARSE_FAILED',
        message: cause instanceof Error ? cause.message : 'The drawing could not be read.',
        format,
        cause,
      });
    });

    return () => {
      cancelled = true;
      controller.abort();
      clearTimeout(announce);
      cancelAnimationFrame(cursorFrame);
      offView();
      offCursor();
      cadView.destroy();
      viewRef.current = null;
      docRef.current?.close();
      docRef.current = null;
    };
  }, [data, format, callbacks, themeRef]);

  // Theme changes recolour without recompiling.
  useEffect(() => {
    viewRef.current?.setPalette(cadPalette(theme, !!scene?.paper));
  }, [theme, scene]);

  useEffect(() => {
    viewRef.current?.setLineweights(lineweights);
  }, [lineweights]);

  const switchLayout = useCallback(
    async (name: string) => {
      let doc = docRef.current;
      const cadView = viewRef.current;
      if (!doc || !cadView || name === layout) return;
      setStage('building');
      setCompileError(null);
      try {
        if (doc.isGone && reopenRef.current) {
          doc = await reopenRef.current();
          if (viewRef.current !== cadView) {
            doc.close();
            return;
          }
          docRef.current = doc;
        }
        const compiled = await doc.compile(name);
        if (viewRef.current !== cadView) return;
        cadView.setPalette(cadPalette(theme, !!compiled.paper));
        cadView.setScene(compiled, (layer) => !hiddenRef.current.has(layer.toLowerCase()));
        setLayout(name);
        setScene(compiled);
      } catch (cause) {
        if (viewRef.current !== cadView) return;
        setCompileError(cause instanceof Error ? cause.message : 'This layout could not be drawn.');
      } finally {
        setStage('ready');
      }
    },
    [layout, theme, hiddenRef],
  );

  const toggleLayer = useCallback((name: string, visible: boolean) => {
    setHidden((prev) => {
      const next = new Set(prev);
      if (visible) next.delete(name.toLowerCase());
      else next.add(name.toLowerCase());
      return next;
    });
    viewRef.current?.setLayerVisible(name, visible);
  }, []);

  const setAllLayers = useCallback(
    (visible: boolean) => {
      const names = info?.layers.map((l) => l.name) ?? [];
      setHidden(visible ? new Set() : new Set(names.map((n) => n.toLowerCase())));
      for (const name of names) viewRef.current?.setLayerVisible(name, visible);
      for (const name of scene?.layerNames ?? []) viewRef.current?.setLayerVisible(name, visible);
    },
    [info, scene],
  );

  const runExport = useCallback(
    async (target: CadExportFormat) => {
      const cadView = viewRef.current;
      if (!cadView) return;
      setExporting(target);
      setExportError(null);
      try {
        // Let the menu close and the spinner paint before heavy work.
        await new Promise((resolve) => setTimeout(resolve, 30));
        const blob = await exportDrawing(cadView, target);
        const name = withExtension(fileName, target);
        const suffix = layout && layout !== 'Model' ? `-${layout.replace(/[\\/:*?"<>|]/g, '_')}` : '';
        downloadBlob(blob, name.replace(/(\.[^.]+)$/, `${suffix}$1`));
        setExportOpen(false);
      } catch (cause) {
        setExportError(cause instanceof Error ? cause.message : 'Export failed.');
      } finally {
        setExporting(null);
      }
    },
    [fileName, layout],
  );

  const ready = stage === 'ready' && !!scene;
  usePublishControls(
    ready
      ? {
          zoom: view ? view.scale / view.fitScale : 1,
          zoomIn: () => viewRef.current?.zoomBy(1.25),
          zoomOut: () => viewRef.current?.zoomBy(0.8),
          fit: () => viewRef.current?.fit(),
          fitLabel: 'Zoom to extents',
          tools: (
            <>
              <ToolButton label="Layers" active={layersOpen} onClick={() => setLayersOpen((v) => !v)}>
                <LayersIcon />
              </ToolButton>
              <ToolButton label="Export drawing" active={exportOpen} onClick={() => setExportOpen((v) => !v)}>
                <ExportIcon />
              </ToolButton>
            </>
          ),
        }
      : {},
  );

  const layerRows = useMemo(() => {
    if (!info || !layersOpen) return [];
    const known = new Map(info.layers.map((l) => [l.name.toLowerCase(), l]));
    for (const name of scene?.layerNames ?? []) {
      if (name && !known.has(name.toLowerCase())) {
        known.set(name.toLowerCase(), { name, color: '#888888', off: false, frozen: false });
      }
    }
    return [...known.values()]
      .map((l) => ({ name: l.name, color: l.color, visible: !hidden.has(l.name.toLowerCase()) }))
      .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
  }, [info, scene, hidden, layersOpen]);

  return (
    <div className="uv-cad">
      <div className="uv-cad-main">
        <div ref={hostRef} className="uv-cad-host" />
        {stage !== 'ready' && (
          <div className="uv-overlay">
            <LoadingPanel
              label={stage === 'reading' ? 'Reading drawing…' : 'Building geometry…'}
              detail={info ? `${info.entityCount.toLocaleString()} objects · ${info.version}` : fileName}
            />
          </div>
        )}
        {compileError && (
          <div className="uv-overlay">
            <ErrorPanel error={{ code: 'RENDER_FAILED', message: compileError }} />
          </div>
        )}
        {exportOpen && ready && (
          <div className="uv-popover uv-export" role="dialog" aria-label="Export drawing">
            <div className="uv-popover-title">Export {layout === 'Model' ? 'model space' : layout}</div>
            {(
              [
                ['pdf', 'PDF', 'Vector, A3, ready to print'],
                ['svg', 'SVG', 'Vector, editable in Illustrator or Inkscape'],
                ['png', 'PNG', 'Image, 4096 px'],
              ] as const
            ).map(([key, label, hint]) => (
              <button
                key={key}
                type="button"
                className="uv-menu-item"
                disabled={exporting !== null}
                onClick={() => runExport(key)}
              >
                <span className="uv-menu-label">{exporting === key ? `Exporting ${label}…` : label}</span>
                <span className="uv-menu-hint">{hint}</span>
              </button>
            ))}
            {exportError && <div className="uv-error-text">{exportError}</div>}
            <div className="uv-menu-note">Hidden layers are left out.</div>
          </div>
        )}
        {layersOpen && ready && (
          <LayerPanel
            layers={layerRows}
            lineweights={lineweights}
            onLineweights={setLineweights}
            onToggle={toggleLayer}
            onAll={setAllLayers}
            onClose={() => setLayersOpen(false)}
          />
        )}
      </div>
      {/* Always there, so that the canvas keeps its size when the drawing arrives. */}
      <div className="uv-statusbar">
        <div className="uv-tabs" role="tablist" aria-label="Layouts">
          {info?.layouts.map((name) => (
            <button
              key={name}
              type="button"
              role="tab"
              aria-selected={name === layout}
              className={`uv-tab${name === layout ? ' uv-tab-active' : ''}`}
              onClick={() => switchLayout(name)}
              disabled={stage !== 'ready'}
            >
              {name}
            </button>
          ))}
        </div>
        {scene && scene.notes.length > 0 && (
          <div className="uv-cad-notes" role="note" title={scene.notes.join('\n')}>
            {scene.notes[0]}
          </div>
        )}
        <div className="uv-status-info" aria-live="off">
          {cursor ? (
            <span className="uv-coords">
              X {formatCoordinate(cursor.x)} &nbsp; Y {formatCoordinate(cursor.y)}
            </span>
          ) : (
            scene && <span className="uv-muted">{scene.segmentCount.toLocaleString()} segments</span>
          )}
        </div>
      </div>
    </div>
  );
}
