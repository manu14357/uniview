import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { usePublishControls } from '../../core/controls';
import { useElementSize, useLatest } from '../../core/hooks';
import { drawScale, pageAt, pageOffsets, rotatedSize, unrotated } from './layout';
import { Page } from './Page';
import { PageQueue } from './pageQueue';
import type { Box, PagedSource, PageSize } from './types';

const GAP = 16;
const PADDING = 24;
const MIN_ZOOM = 0.1;
const MAX_ZOOM = 8;
const ZOOM_STEP = 1.2;

type FitMode = 'auto' | 'width' | 'page' | null;

/** A point of a page and where it was on screen, to find it again after the layout changed. */
interface Anchor {
  index: number;
  fraction: number;
  offsetY: number;
  xFraction: number;
  offsetX: number;
}

interface Layout {
  widths: number[];
  heights: number[];
  tops: number[];
  total: number;
  contentWidth: number;
}

export interface PagedViewProps {
  /** The document, or null while it is being opened: then `children` are shown. */
  source: PagedSource | null;
  /** Size of every page known so far. May grow while a long document is laid out; keep the array when nothing changed. */
  pages: readonly PageSize[];
  /** False while more pages may come. Default true. */
  complete?: boolean;
  /** 1-based. */
  initialPage?: number;
  /** For screen readers, such as "PDF document". */
  label: string;
  /** What a page is called: "Page" or "Slide". */
  noun?: string;
  /** Called once per source when its first page is on screen, or could not be drawn. */
  onShown?: () => void;
  /** Shown instead of the pages while there is no source: a loading panel, a password form. */
  children?: ReactNode;
}

const clampZoom = (zoom: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));

/** The ratio of the screen, followed when the window moves to another one or the browser zooms. */
function usePixelRatio(): number {
  const read = () => Math.min(window.devicePixelRatio || 1, 3);
  const [ratio, setRatio] = useState(read);
  useEffect(() => {
    const update = () => setRatio(read());
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  return ratio;
}

function anchorAt(layout: Layout, top: number, left: number, offsetX: number, offsetY: number): Anchor {
  const y = top + offsetY;
  const index = pageAt(layout.tops, y);
  return {
    index,
    fraction: (y - layout.tops[index]) / Math.max(1, layout.heights[index]),
    offsetY,
    xFraction: (left + offsetX) / Math.max(1, layout.contentWidth),
    offsetX,
  };
}

/**
 * Scrolls through the pages of a document: the one view for PDF, Word and
 * PowerPoint. Only pages on or near the screen exist. It zooms, fits, turns,
 * publishes the toolbar controls, and asks the source (see `types.ts`) to draw
 * what is visible, the most urgent first.
 */
export function PagedView({
  source,
  pages,
  complete = true,
  initialPage = 1,
  label,
  noun = 'Page',
  onShown,
  children,
}: PagedViewProps) {
  const [fit, setFit] = useState<FitMode>('auto');
  const [customZoom, setCustomZoom] = useState(1);
  const [rotation, setRotation] = useState(0);
  const [scrollBox, setScrollBox] = useState({ top: 0, left: 0 });
  const [zooming, setZooming] = useState(false);
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const dpr = usePixelRatio();
  const anchor = useRef<Anchor | null>(null);
  const previousLayout = useRef<Layout | null>(null);
  const startPage = useRef(Math.max(1, Math.round(initialPage) || 1));
  const shownFor = useRef<PagedSource | null>(null);
  const callbacks = useLatest({ onShown });

  const rotated = useMemo(() => pages.map((page) => rotatedSize(page, rotation)), [pages, rotation]);

  // Zoom for the fit modes, from the first page.
  const first = rotated[0];
  const fitZoom = (mode: Exclude<FitMode, null>) => {
    if (!first || !size.width) return 1;
    const width = (size.width - PADDING * 2) / Math.max(1, first.width);
    const page = Math.min(width, (size.height - PADDING * 2) / Math.max(1, first.height));
    if (mode === 'width') return clampZoom(width);
    if (mode === 'page') return clampZoom(page);
    return clampZoom(first.width > first.height ? page : Math.min(width, 1.5));
  };
  const zoom = fit ? fitZoom(fit) : customZoom;

  const layout = useMemo<Layout>(() => {
    // Whole device pixels, so that the canvas pixels meet those of the screen.
    const length = (value: number) => Math.max(1, Math.floor(value * zoom * dpr)) / dpr;
    const widths = rotated.map((page) => length(page.width));
    const heights = rotated.map((page) => length(page.height));
    const { tops, total } = pageOffsets(heights, GAP, PADDING);
    const maxWidth = widths.reduce((m, w) => Math.max(m, w), 0);
    return { widths, heights, tops, total, contentWidth: Math.max(size.width, maxWidth + PADDING * 2) };
  }, [rotated, zoom, dpr, size.width]);

  // Keep the point under the cursor (or the centre) still when the zoom changes.
  const rememberAnchor = useCallback(
    (clientX?: number, clientY?: number) => {
      const el = scrollRef.current;
      if (!el || !layout.tops.length) return;
      const rect = el.getBoundingClientRect();
      const offsetX = clientX === undefined ? el.clientWidth / 2 : clientX - rect.left;
      const offsetY = clientY === undefined ? el.clientHeight / 2 : clientY - rect.top;
      anchor.current = anchorAt(layout, el.scrollTop, el.scrollLeft, offsetX, offsetY);
    },
    [layout, scrollRef],
  );

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el || !layout.tops.length || !size.height) return;
    const before = previousLayout.current;
    previousLayout.current = layout;
    if (startPage.current > 1) {
      // The page may not be laid out yet; the reader may also scroll meanwhile.
      if (startPage.current > layout.tops.length && !complete) return;
      const index = Math.min(layout.tops.length, startPage.current) - 1;
      startPage.current = 1;
      el.scrollTop = layout.tops[index] - PADDING / 2;
      return;
    }
    if (!before) return;
    const wanted = anchor.current;
    anchor.current = null;
    if (!wanted && before === layout) return;
    // A resized window, or pages that turned out to have another size: stay at the same place.
    const a = wanted ?? anchorAt(before, scrollBox.top, scrollBox.left, size.width / 2, 0);
    const index = Math.min(a.index, layout.tops.length - 1);
    const top = layout.tops[index] + a.fraction * layout.heights[index] - a.offsetY;
    if (wanted || scrollBox.top > 0) el.scrollTop = top;
    el.scrollLeft = a.xFraction * layout.contentWidth - a.offsetX;
    // Where the reader is now is only read when the layout changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [layout, complete, scrollRef, size.height]);

  const zoomTo = useCallback(
    (next: number, clientX?: number, clientY?: number) => {
      rememberAnchor(clientX, clientY);
      setFit(null);
      setCustomZoom(clampZoom(next));
      setZooming(true);
    },
    [rememberAnchor],
  );

  useEffect(() => {
    if (!zooming) return;
    const timer = setTimeout(() => setZooming(false), 200);
    return () => clearTimeout(timer);
  }, [zooming, zoom]);

  // Track scrolling, once per frame.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    let frame = 0;
    const onScroll = () => {
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        setScrollBox({ top: el.scrollTop, left: el.scrollLeft });
      });
    };
    el.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      el.removeEventListener('scroll', onScroll);
      cancelAnimationFrame(frame);
    };
  }, [scrollRef]);

  // Ctrl/Cmd + wheel (and trackpad pinch) zooms around the cursor.
  const zoomRef = useLatest({ zoom, zoomTo });
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const { zoom: current, zoomTo: apply } = zoomRef.current;
      apply(current * Math.exp(-event.deltaY * 0.0025), event.clientX, event.clientY);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [scrollRef, zoomRef]);

  const pageCount = pages.length;
  const viewTop = scrollBox.top;
  const viewBottom = viewTop + size.height;
  const from = pageCount ? pageAt(layout.tops, viewTop - size.height * 0.5) : 0;
  const to = pageCount && size.height ? pageAt(layout.tops, viewBottom + size.height * 0.5) : -1;
  const atEnd = viewBottom >= layout.total - 2 && viewTop > 0;
  const currentPage = pageCount ? (atEnd ? pageCount : pageAt(layout.tops, viewTop + size.height / 3) + 1) : 0;

  const goTo = useCallback(
    (index: number, y = 0) => {
      const el = scrollRef.current;
      const target = Math.min(pageCount - 1, Math.max(0, Math.round(index)));
      if (!el || target < 0) return;
      const within = rotation ? 0 : Math.min(layout.heights[target], Math.max(0, y) * zoom);
      el.scrollTop = layout.tops[target] + within - PADDING / 2;
    },
    [layout, pageCount, rotation, scrollRef, zoom],
  );
  const goToRef = useLatest(goTo);
  const navigate = useCallback((index: number, y?: number) => goToRef.current(index, y), [goToRef]);

  usePublishControls(
    source && pageCount
      ? {
          zoom,
          zoomIn: () => zoomTo(zoom * ZOOM_STEP),
          zoomOut: () => zoomTo(zoom / ZOOM_STEP),
          fit: () => {
            rememberAnchor();
            setFit(fit === 'width' ? 'page' : 'width');
          },
          fitLabel: fit === 'width' ? 'Fit page' : 'Fit width',
          rotate: () => {
            rememberAnchor();
            setRotation((r) => (r + 90) % 360);
          },
          page: currentPage,
          pageCount,
          goToPage: (page) => goTo(page - 1),
          pageNoun: noun,
        }
      : {},
  );

  /** How many pages away from the screen a page is. */
  const distance = useLatest((index: number) => {
    const firstVisible = pageAt(layout.tops, viewTop);
    const lastVisible = pageAt(layout.tops, viewBottom);
    return Math.max(0, firstVisible - index, index - lastVisible);
  });
  const queue = useMemo(() => new PageQueue((index) => distance.current(index)), [distance]);

  const onDrawn = useCallback(() => {
    if (shownFor.current === source) return;
    shownFor.current = source;
    callbacks.current.onShown?.();
  }, [source, callbacks]);

  /** The part of a page that is on screen, on the page as the source knows it. */
  const visiblePart = (index: number, left: number): Box | undefined => {
    const [top, width, height] = [layout.tops[index], layout.widths[index], layout.heights[index]];
    const x = Math.max(0, scrollBox.left - left);
    const y = Math.max(0, viewTop - top);
    const right = Math.min(width, scrollBox.left + size.width - left);
    const bottom = Math.min(height, viewBottom - top);
    if (right <= x || bottom <= y) return undefined;
    const part = { x: x / zoom, y: y / zoom, width: (right - x) / zoom, height: (bottom - y) / zoom };
    return unrotated(part, pages[index], rotation);
  };

  return (
    <div ref={scrollRef} className="uv-pages" tabIndex={0} aria-label={label} role="document">
      {!source && children}
      {source && (
        <div className="uv-pages-content" style={{ height: layout.total, width: layout.contentWidth }}>
          {Array.from({ length: Math.max(0, to - from + 1) }, (_, i) => {
            const index = from + i;
            const left = Math.max(PADDING, Math.round(((size.width - layout.widths[index]) / 2) * dpr) / dpr);
            const partial = drawScale(pages[index], zoom, dpr).partial;
            return (
              <Page
                key={index}
                source={source}
                queue={queue}
                index={index}
                page={pages[index]}
                zoom={zoom}
                dpr={dpr}
                rotation={rotation}
                top={layout.tops[index]}
                left={left}
                width={layout.widths[index]}
                height={layout.heights[index]}
                visible={partial ? visiblePart(index, left) : undefined}
                noun={noun}
                deferred={zooming}
                onNavigate={navigate}
                onDrawn={onDrawn}
              />
            );
          })}
        </div>
      )}
    </div>
  );
}
