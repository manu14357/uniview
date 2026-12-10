import { useCallback, useEffect, useRef, useState, type PointerEvent, type SyntheticEvent } from 'react';
import { usePublishControls } from '../../core/controls';
import { useElementSize, useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { decodeTiff } from './decodeTiff';

const MIME: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  bmp: 'image/bmp',
  svg: 'image/svg+xml',
};
const MARGIN = 24;
const MIN_ZOOM = 0.02;
const MAX_ZOOM = 64;

interface View {
  zoom: number;
  x: number;
  y: number;
}

export default function ImageRenderer({ data, format, initialPage, onReady, onFail }: RendererProps) {
  const [hostRef, size] = useElementSize<HTMLDivElement>();
  const [urls, setUrls] = useState<string[]>([]);
  const [page, setPage] = useState(1);
  const [natural, setNatural] = useState<{ width: number; height: number } | null>(null);
  const [rotation, setRotation] = useState(0);
  const [fit, setFit] = useState(true);
  const [view, setView] = useState<View>({ zoom: 1, x: 0, y: 0 });
  const drag = useRef<{ id: number; x: number; y: number } | null>(null);
  const callbacks = useLatest({ onReady, onFail });
  const reported = useRef(false);

  // Turn the bytes into object URLs (TIFF pages are converted to PNG).
  useEffect(() => {
    let cancelled = false;
    let created: string[] = [];
    (async () => {
      const blobs = format === 'tiff' ? await decodeTiff(data) : [new Blob([data], { type: MIME[format] ?? '' })];
      if (cancelled) return;
      created = blobs.map((blob) => URL.createObjectURL(blob));
      setUrls(created);
      setPage(Math.min(blobs.length, Math.max(1, initialPage)));
    })().catch((cause: unknown) => {
      if (!cancelled) {
        callbacks.current.onFail({
          code: 'PARSE_FAILED',
          message: cause instanceof Error ? cause.message : 'This image could not be read.',
          format,
          cause,
        });
      }
    });
    return () => {
      cancelled = true;
      created.forEach((url) => URL.revokeObjectURL(url));
    };
    // initialPage only applies when the file opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data, format, callbacks]);

  const turned = natural && rotation % 180 !== 0 ? { width: natural.height, height: natural.width } : natural;
  const fitZoom = turned
    ? Math.min(1, (size.width - MARGIN * 2) / turned.width, (size.height - MARGIN * 2) / turned.height)
    : 1;
  const current = fit ? { zoom: Math.max(MIN_ZOOM, fitZoom), x: 0, y: 0 } : view;

  const zoomAt = useCallback(
    (factor: number, px = size.width / 2, py = size.height / 2) => {
      const base = fit ? { zoom: Math.max(MIN_ZOOM, fitZoom), x: 0, y: 0 } : view;
      const zoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, base.zoom * factor));
      const k = zoom / base.zoom;
      // Keep the point under (px, py) in place.
      const dx = px - size.width / 2;
      const dy = py - size.height / 2;
      setFit(false);
      setView({ zoom, x: dx - (dx - base.x) * k, y: dy - (dy - base.y) * k });
    },
    [fit, fitZoom, view, size.width, size.height],
  );

  const zoomRef = useLatest(zoomAt);
  useEffect(() => {
    const el = hostRef.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const rect = el.getBoundingClientRect();
      zoomRef.current(Math.exp(-event.deltaY * 0.002), event.clientX - rect.left, event.clientY - rect.top);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [hostRef, zoomRef]);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY };
    event.currentTarget.setPointerCapture(event.pointerId);
    if (fit) {
      setFit(false);
      setView(current);
    }
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== event.pointerId) return;
    const dx = event.clientX - d.x;
    const dy = event.clientY - d.y;
    d.x = event.clientX;
    d.y = event.clientY;
    setView((v) => ({ ...v, x: v.x + dx, y: v.y + dy }));
  };
  const endDrag = () => {
    drag.current = null;
  };

  const onLoad = (event: SyntheticEvent<HTMLImageElement>) => {
    const img = event.currentTarget;
    setNatural({ width: img.naturalWidth || 300, height: img.naturalHeight || 150 });
    if (!reported.current) {
      reported.current = true;
      callbacks.current.onReady({ pageCount: urls.length });
    }
  };
  const onError = () =>
    callbacks.current.onFail({
      code: 'RENDER_FAILED',
      message: `This ${format.toUpperCase()} image could not be displayed by the browser.`,
      format,
    });

  usePublishControls(
    natural
      ? {
          zoom: current.zoom,
          zoomIn: () => zoomAt(1.25),
          zoomOut: () => zoomAt(0.8),
          fit: () => (fit ? (setFit(false), setView({ zoom: 1, x: 0, y: 0 })) : setFit(true)),
          fitLabel: fit ? 'Actual size' : 'Fit to window',
          rotate: () => setRotation((r) => (r + 90) % 360),
          ...(urls.length > 1
            ? {
                page,
                pageCount: urls.length,
                goToPage: (n: number) => setPage(Math.min(urls.length, Math.max(1, Math.round(n)))),
                pageNoun: 'Page',
              }
            : {}),
        }
      : {},
  );

  const url = urls[page - 1];
  return (
    <div
      ref={hostRef}
      className="uv-image"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onDoubleClick={(event) => {
        const rect = event.currentTarget.getBoundingClientRect();
        if (fit) zoomAt(2 / Math.max(MIN_ZOOM, fitZoom), event.clientX - rect.left, event.clientY - rect.top);
        else setFit(true);
      }}
    >
      {!natural && <LoadingPanel label="Loading image…" />}
      {url && (
        <img
          key={url}
          src={url}
          alt=""
          draggable={false}
          onLoad={onLoad}
          onError={onError}
          className={`uv-image-img${current.zoom >= 4 ? ' uv-pixelated' : ''}`}
          style={{
            visibility: natural ? 'visible' : 'hidden',
            width: natural?.width,
            height: natural?.height,
            transform: `translate(${size.width / 2 + current.x}px, ${size.height / 2 + current.y}px) translate(-50%, -50%) rotate(${rotation}deg) scale(${current.zoom})`,
          }}
        />
      )}
      {natural && (
        <div className="uv-image-info uv-muted">
          {natural.width} × {natural.height} px
        </div>
      )}
    </div>
  );
}
