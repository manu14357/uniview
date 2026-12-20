import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { usePublishControls } from '../../core/controls';
import { useElementSize, useLatest } from '../../core/hooks';
import { drawScale, largestZoom, pageAt, pageOffsets, rotatedSize, unrotated } from './layout';
import { Page } from './Page';
import { PageQueue } from './pageQueue';
import type { Box, PagedSource, PageSize } from './types';

const GAP = 16;
const PADDING = 24;
const MIN_ZOOM = 0.1;
const MAX_ZOOM = 8;
const ZOOM_STEP = 1.2;

type FitMode = 'auto' | 'width' | 'page' | null;

/** A point of a page, as a fraction of its size, and where it was on screen, to find it again after the layout changed. */
interface Anchor {
  index: number;
  x: number;
  y: number;
  offsetX: number;
  offsetY: number;
}

interface Layout {
  widths: number[];
  heights: number[];
  lefts: number[];
  tops: number[];
  total: number;
  viewWidth: number;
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
  const index = pageAt(layout.tops, top + offsetY);
  return {
    index,
    x: (left + offsetX - layout.lefts[index]) / layout.widths[index],
    y: (top + offsetY - layout.tops[index]) / layout.heights[index],
    offsetX,
    offsetY,
  };
}

const fits = (layout: Layout, index: number) => layout.widths[index] + PADDING * 2 <= layout.viewWidth;

/** Where to scroll to see a page: its middle, or its left edge when it is wider than the view. */
function leftToShow(layout: Layout, index: number): number {
  if (!fits(layout, index)) return layout.lefts[index] - PADDING;
  return layout.lefts[index] + (layout.widths[index] - layout.viewWidth) / 2;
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
  const [scrollRef, measured] = useElementSize<HTMLDivElement>();
  // While a host hides the view, as behind a tab, the pages stay as they were.
  const shownSize = useRef(measured);
  if (measured.width && measured.height) shownSize.current = measured;
  const size = shownSize.current;
  const dpr = usePixelRatio();
  const anchor = useRef<Anchor | null>(null);
  const previousLayout = useRef<Layout | null>(null);
  const startPage = useRef(Math.max(1, Math.round(initialPage) || 1));
  const shownFor = useRef<PagedSource | null>(null);
  const callbacks = useLatest({ onShown });

  const rotated = useMemo(() => pages.map((page) => rotatedSize(page, rotation)), [pages, rotation]);

  // Thousands of pages can be too much for the browser at a high zoom: the last ones would be out of reach.
  const maxZoom = useMemo(() => largestZoom(rotated, GAP, MAX_ZOOM), [rotated]);
  // Zoom for the fit modes, from the first page. In a view smaller than its margins, a page still has a size.
  const first = rotated[0];
  const widthZoom = first ? Math.max(1, size.width - PADDING * 2) / Math.max(1, first.width) : 1;
  const pageZoom = first ? Math.min(widthZoom, Math.max(1, size.height - PADDING * 2) / Math.max(1, first.height)) : 1;
  const fitZoom = (mode: Exclude<FitMode, null>) => {
    if (!first || !size.width) return Math.min(1, maxZoom);
    if (mode === 'width') return Math.min(maxZoom, widthZoom);
    if (mode === 'page') return Math.min(maxZoom, pageZoom);
    return Math.min(maxZoom, first.width > first.height ? pageZoom : Math.min(widthZoom, 1.5));
  };
  const zoom = fit ? fitZoom(fit) : Math.min(maxZoom, customZoom);
  /** The plan of a factory is larger than what the smallest zoom shows: then one may go on until it is all there. */
  const minZoom = Math.min(MIN_ZOOM, pageZoom, maxZoom);

  const layout = useMemo<Layout>(() => {
    // Whole device pixels, so that the canvas pixels meet those of the screen.
    const length = (value: number) => Math.max(1, Math.floor(value * zoom * dpr)) / dpr;
    const widths = rotated.map((page) => length(page.width));
    const heights = rotated.map((page) => length(page.height));
    const { tops, total } = pageOffsets(heights, GAP, PADDING);
    const maxWidth = widths.reduce((m, w) => Math.max(m, w), 0);
    const contentWidth = Math.max(size.width, maxWidth + PADDING * 2);
    const lefts = widths.map((width) => Math.round(((contentWidth - width) / 2) * dpr) / dpr);
    return { widths, heights, lefts, tops, total, viewWidth: size.width, contentWidth };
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
    if (!before) el.scrollLeft = leftToShow(layout, 0);
    if (startPage.current > 1) {
      // The page may not be laid out yet; the reader may also scroll meanwhile.
      if (startPage.current > layout.tops.length && !complete) return;
      const index = Math.min(layout.tops.length, startPage.current) - 1;
      startPage.current = 1;
      el.scrollTop = layout.tops[index] - PADDING / 2;
      el.scrollLeft = leftToShow(layout, index);
      return;
    }
    if (!before) return;
    const wanted = anchor.current;
    anchor.current = null;
    if (!wanted && before === layout) return;
    // A resized window, or pages that turned out to have another size: stay at the same place.
    const a = wanted ?? anchorAt(before, scrollBox.top, el.scrollLeft, before.viewWidth / 2, 0);
    const index = Math.min(a.index, layout.tops.length - 1);
    if (wanted || scrollBox.top > 0) el.scrollTop = layout.tops[index] + a.y * layout.heights[index] - a.offsetY;
    // A page that fits is in the middle, as if the pages around it were no wider.
    const resized = wanted !== null || before.viewWidth !== layout.viewWidth;
    const left = layout.lefts[index] + a.x * layout.widths[index] - (wanted ? a.offsetX : layout.viewWidth / 2);
    el.scrollLeft = resized && fits(layout, index) ? leftToShow(layout, index) : left;
    // Where the reader is now is only read when the layout changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [layout, complete, scrollRef, size.height]);

  const zoomTo = useCallback(
    (next: number, clientX?: number, clientY?: number) => {
      rememberAnchor(clientX, clientY);
      setFit(null);
      setCustomZoom(Math.min(maxZoom, Math.max(minZoom, next)));
      setZooming(true);
    },
    [rememberAnchor, minZoom, maxZoom],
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
      const left = layout.lefts[target] - el.scrollLeft;
      const hidden = left < 0 || left + layout.widths[target] > layout.viewWidth;
      if (hidden && fits(layout, target)) el.scrollLeft = leftToShow(layout, target);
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

  // Nothing is drawn in a hidden view, but the document is there: a host may wait for that to show it.
  useEffect(() => {
    if (source && pageCount && !scrollRef.current?.clientHeight) onDrawn();
  }, [source, pageCount, onDrawn, scrollRef]);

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
    // The pages are placed from the left, also in a host page that is written from right to left.
    <div ref={scrollRef} className="uv-pages" dir={source ? 'ltr' : undefined} tabIndex={0} aria-label={label} role="document">
      {!source && children}
      {source && (
        <div className="uv-pages-content" style={{ height: layout.total, width: layout.contentWidth }}>
          {Array.from({ length: Math.max(0, to - from + 1) }, (_, i) => {
            const index = from + i;
            const left = layout.lefts[index];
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
