import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { usePublishControls } from '../../core/controls';
import { useElementSize, useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { EngineError } from '../shared/engineHost';
import { takeImageRead, type OpenImage } from './preload';
import { TiffPage } from './TiffPage';
import { visibleArea, type View } from './viewArea';

const MARGIN = 24;
const MIN_ZOOM = 0.02;
const MAX_ZOOM = 64;

/** Where a key moves the window over the picture, in steps. */
const MOVES: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};
const KEY_STEP = 60;

/** A huge picture is fitted at less than the zoom one can reach by hand. */
const clampZoom = (zoom: number, fitted: number) => Math.min(MAX_ZOOM, Math.max(Math.min(MIN_ZOOM, fitted), zoom));

/** The size at which an image is shown at 100 %; faxes have pixels that are not square. */
function shownSize({ picture, tiff }: OpenImage, page: number) {
  if (picture) return { width: picture.width, height: picture.height };
  const { width, height, aspect } = tiff.info.pages[page - 1];
  return aspect < 1 ? { width, height: height / aspect } : { width: width * aspect, height };
}

export default function ImageRenderer({ data, large, fileName, format, initialPage, onReady, onFail }: RendererProps) {
  const [hostRef, size] = useElementSize<HTMLDivElement>();
  const [image, setImage] = useState<OpenImage | null>(null);
  const [page, setPage] = useState(1);
  /** The page that is drawn; the one before stays until the next one is. */
  const [shown, setShown] = useState({ page: 1, damaged: false });
  const [problem, setProblem] = useState('');
  const [rotation, setRotation] = useState(0);
  const [fit, setFit] = useState(true);
  const [view, setView] = useState<View>({ zoom: 1, x: 0, y: 0 });
  const drag = useRef<{ id: number; x: number; y: number } | null>(null);
  const callbacks = useLatest({ onReady, onFail });
  const firstPage = useLatest(initialPage);

  useEffect(() => {
    let closed = false;
    const opening = takeImageRead(data, format, large);
    opening.image.then(
      (result) => {
        if (closed) return;
        const info = result.tiff?.info;
        const pageCount = info?.pages.length ?? 1;
        setImage(result);
        setPage(Math.min(pageCount, Math.max(1, firstPage.current)));
        callbacks.current.onReady({ pageCount, title: info?.title || undefined, author: info?.author || undefined });
      },
      (cause: unknown) => {
        if (closed) return;
        callbacks.current.onFail({
          code: cause instanceof EngineError && cause.code === 'unsupported' ? 'UNSUPPORTED_FORMAT' : 'PARSE_FAILED',
          message: cause instanceof Error ? cause.message : 'This image could not be read.',
          format,
          cause,
        });
      },
    );
    return () => {
      closed = true;
      opening.drop();
    };
  }, [data, large, format, callbacks, firstPage]);

  const pageCount = image?.tiff?.info.pages.length ?? 1;
  const natural = image && shownSize(image, shown.page);
  const turned = natural && rotation % 180 !== 0 ? { width: natural.height, height: natural.width } : natural;
  // In a window smaller than the margins, the picture still has a size.
  const room = (length: number) => Math.max(1, length - MARGIN * 2);
  const fitZoom = turned ? Math.min(1, room(size.width) / turned.width, room(size.height) / turned.height) : 1;
  const current = fit ? { zoom: fitZoom, x: 0, y: 0 } : view;

  const zoomAt = useCallback(
    (factor: number, px = size.width / 2, py = size.height / 2) => {
      const base = fit ? { zoom: fitZoom, x: 0, y: 0 } : view;
      const zoom = clampZoom(base.zoom * factor, fitZoom);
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
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || d.id !== event.pointerId) return;
    const dx = event.clientX - d.x;
    const dy = event.clientY - d.y;
    if (!dx && !dy) return;
    d.x = event.clientX;
    d.y = event.clientY;
    // Only now: a click alone leaves it fitted, which a double click looks at.
    setFit(false);
    setView((v) => {
      const from = fit ? current : v;
      return { zoom: from.zoom, x: from.x + dx, y: from.y + dy };
    });
  };
  const endDrag = () => {
    drag.current = null;
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const move = MOVES[event.key];
    if (!move || fit || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    setView((v) => ({ ...v, x: v.x - move[0] * KEY_STEP, y: v.y - move[1] * KEY_STEP }));
  };

  const goToPage = (next: number) => {
    setProblem('');
    setPage(Math.min(pageCount, Math.max(1, Math.round(next))));
  };
  usePublishControls(
    natural
      ? {
          zoom: current.zoom,
          zoomIn: () => zoomAt(1.25),
          zoomOut: () => zoomAt(0.8),
          fit: () => (fit ? (setFit(false), setView({ zoom: 1, x: 0, y: 0 })) : setFit(true)),
          fitLabel: fit ? 'Actual size' : 'Fit to window',
          rotate: () => setRotation((r) => (r + 90) % 360),
          ...(pageCount > 1 ? { page, pageCount, goToPage, pageNoun: 'Page' } : {}),
        }
      : {},
  );

  const picture = image?.picture;
  const tiff = image?.tiff;
  // Shapes get their real size, as browsers enlarge only a picture of them otherwise.
  const ownZoom = picture?.isVector ? current.zoom : 1;
  const pixels = tiff?.info.pages[shown.page - 1];
  const seen = natural && size.width > 0 ? visibleArea(size, natural, current, rotation) : null;
  return (
    <div
      ref={hostRef}
      className="uv-image"
      tabIndex={0}
      role="group"
      aria-label={fileName}
      onKeyDown={onKeyDown}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onDoubleClick={(event) => {
        const rect = event.currentTarget.getBoundingClientRect();
        if (fit) zoomAt(2 / fitZoom, event.clientX - rect.left, event.clientY - rect.top);
        else setFit(true);
      }}
    >
      {natural ? (
        <div
          className={`uv-image-sheet${current.zoom >= 4 && !picture?.isVector ? ' uv-pixelated' : ''}${picture?.isVector ? '' : ' uv-image-scaled'}`}
          style={{
            width: natural.width * ownZoom,
            height: natural.height * ownZoom,
            transform: `translate(${size.width / 2 + current.x}px, ${size.height / 2 + current.y}px) translate(-50%, -50%) rotate(${rotation}deg) scale(${current.zoom / ownZoom})`,
          }}
        >
          {picture && <img src={picture.url} alt={fileName} draggable={false} />}
          {tiff && pixels && (
            <TiffPage
              file={tiff}
              page={page - 1}
              zoom={(current.zoom * natural.width) / pixels.width}
              visible={
                seen && {
                  x: (seen.x * pixels.width) / natural.width,
                  y: (seen.y * pixels.height) / natural.height,
                  width: (seen.width * pixels.width) / natural.width,
                  height: (seen.height * pixels.height) / natural.height,
                }
              }
              onShown={(index, damaged) => setShown({ page: index + 1, damaged })}
              onProblem={setProblem}
            />
          )}
        </div>
      ) : (
        <LoadingPanel label="Loading image…" />
      )}
      {natural && (
        <div className="uv-image-info uv-muted">
          {Math.round(pixels?.width ?? natural.width)} × {Math.round(pixels?.height ?? natural.height)} px
          {pixels?.resolution ? ` · ${Math.round(pixels.resolution)} dpi` : ''}
        </div>
      )}
      {(problem || shown.damaged) && (
        <div className="uv-image-info uv-image-problem" role="status">
          {problem || 'A part of this page is damaged and could not be read.'}
        </div>
      )}
    </div>
  );
}
