import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import type { PDFDocumentLoadingTask, PDFDocumentProxy } from 'pdfjs-dist';
import { usePublishControls } from '../../core/controls';
import { useElementSize, useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { PdfPage } from './PdfPage';
import { loadPdfJs, pageAt, pageOffsets, rotatedSize, type PageSize } from './pdfjs';

/** PDF points to CSS pixels: 100 % shows the page at its printed size. */
const CSS_UNITS = 96 / 72;
const GAP = 16;
const PADDING = 24;
const MIN_ZOOM = 0.1;
const MAX_ZOOM = 8;
const ZOOM_STEP = 1.2;

type FitMode = 'auto' | 'width' | 'page' | null;

interface Anchor {
  index: number;
  fraction: number;
  offsetY: number;
  xFraction: number;
  offsetX: number;
}

const clampZoom = (zoom: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));

export default function PdfRenderer({ data, initialPage, onReady, onFail }: RendererProps) {
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [baseSizes, setBaseSizes] = useState<PageSize[]>([]);
  const [password, setPassword] = useState<string | undefined>();
  const [passwordPrompt, setPasswordPrompt] = useState<'need' | 'wrong' | null>(null);
  const [fit, setFit] = useState<FitMode>('auto');
  const [customZoom, setCustomZoom] = useState(1);
  const [rotation, setRotation] = useState(0);
  const [scrollBox, setScrollBox] = useState({ top: 0, left: 0 });
  const [zooming, setZooming] = useState(false);
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const anchor = useRef<Anchor | null>(null);
  const initialScrollDone = useRef(false);
  const callbacks = useLatest({ onReady, onFail });

  // Open the document.
  useEffect(() => {
    let cancelled = false;
    let task: PDFDocumentLoadingTask | null = null;
    (async () => {
      const pdfjs = await loadPdfJs();
      task = pdfjs.getDocument({
        data: new Uint8Array(data.slice(0)),
        password,
        isEvalSupported: false,
        enableXfa: false,
      });
      const pdf = await task.promise;
      if (cancelled) return;
      const first = await pdf.getPage(1);
      const firstView = first.getViewport({ scale: 1 });
      const sizes = Array.from({ length: pdf.numPages }, () => ({ width: firstView.width, height: firstView.height }));
      setPasswordPrompt(null);
      setDoc(pdf);
      setBaseSizes(sizes);
      const meta = await pdf.getMetadata().catch(() => null);
      if (cancelled) return;
      const info = (meta?.info ?? {}) as { Title?: string; Author?: string };
      callbacks.current.onReady({
        pageCount: pdf.numPages,
        title: info.Title || undefined,
        author: info.Author || undefined,
      });
      // Learn the real size of every page in the background.
      let changed = false;
      for (let i = 1; i < pdf.numPages && !cancelled; i++) {
        const page = await pdf.getPage(i + 1);
        const view = page.getViewport({ scale: 1 });
        if (view.width !== sizes[i].width || view.height !== sizes[i].height) {
          sizes[i] = { width: view.width, height: view.height };
          changed = true;
        }
        if (changed && (i % 25 === 0 || i === pdf.numPages - 1)) {
          changed = false;
          if (!cancelled) setBaseSizes(sizes.slice());
        }
      }
    })().catch((error: { name?: string; code?: number; message?: string }) => {
      if (cancelled) return;
      if (error?.name === 'PasswordException') {
        setPasswordPrompt(error.code === 2 ? 'wrong' : 'need');
        return;
      }
      callbacks.current.onFail({
        code: 'PARSE_FAILED',
        message: error?.message ? `This PDF could not be opened: ${error.message}` : 'This PDF could not be opened.',
        format: 'pdf',
        cause: error,
      });
    });
    return () => {
      cancelled = true;
      void task?.destroy();
      setDoc(null);
    };
  }, [data, password, callbacks]);

  const rotated = useMemo(() => baseSizes.map((s) => rotatedSize(s, rotation)), [baseSizes, rotation]);

  // Zoom for the fit modes, from the first page.
  const fitZoom = useCallback(
    (mode: Exclude<FitMode, null>) => {
      const first = rotated[0];
      if (!first || !size.width) return 1;
      const width = (size.width - PADDING * 2) / (first.width * CSS_UNITS);
      const page = (size.height - PADDING * 2) / (first.height * CSS_UNITS);
      if (mode === 'width') return clampZoom(width);
      if (mode === 'page') return clampZoom(Math.min(width, page));
      return clampZoom(first.width > first.height ? Math.min(width, page) : Math.min(width, 1.5));
    },
    [rotated, size.width, size.height],
  );
  const zoom = fit ? fitZoom(fit) : customZoom;
  const scale = zoom * CSS_UNITS;

  const layout = useMemo(() => {
    const widths = rotated.map((s) => Math.floor(s.width * scale));
    const heights = rotated.map((s) => Math.floor(s.height * scale));
    const { tops, total } = pageOffsets(heights, GAP, PADDING);
    const maxWidth = widths.reduce((m, w) => Math.max(m, w), 0);
    return { widths, heights, tops, total, contentWidth: Math.max(size.width, maxWidth + PADDING * 2) };
  }, [rotated, scale, size.width]);

  // Keep the point under the cursor (or the centre) still when the scale changes.
  const rememberAnchor = useCallback(
    (clientX?: number, clientY?: number) => {
      const el = scrollRef.current;
      if (!el || !layout.tops.length) return;
      const rect = el.getBoundingClientRect();
      const offsetY = clientY === undefined ? el.clientHeight / 2 : clientY - rect.top;
      const offsetX = clientX === undefined ? el.clientWidth / 2 : clientX - rect.left;
      const y = el.scrollTop + offsetY;
      const index = pageAt(layout.tops, y);
      anchor.current = {
        index,
        fraction: (y - layout.tops[index]) / Math.max(1, layout.heights[index]),
        offsetY,
        xFraction: (el.scrollLeft + offsetX) / Math.max(1, layout.contentWidth),
        offsetX,
      };
    },
    [layout, scrollRef],
  );

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el || !layout.tops.length || !size.height) return;
    if (!initialScrollDone.current) {
      initialScrollDone.current = true;
      const index = Math.min(layout.tops.length, Math.max(1, initialPage)) - 1;
      if (index > 0) el.scrollTop = layout.tops[index] - PADDING / 2;
      return;
    }
    const a = anchor.current;
    if (!a) return;
    anchor.current = null;
    el.scrollTop = layout.tops[a.index] + a.fraction * layout.heights[a.index] - a.offsetY;
    el.scrollLeft = a.xFraction * layout.contentWidth - a.offsetX;
  }, [layout, initialPage, scrollRef, size.height]);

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
  }, [scrollRef, doc]);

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
  }, [scrollRef, zoomRef, doc]);

  const pageCount = baseSizes.length;
  const viewTop = scrollBox.top;
  const viewBottom = viewTop + size.height;
  const first = pageCount ? pageAt(layout.tops, viewTop - size.height * 0.5) : 0;
  const last = pageCount ? pageAt(layout.tops, viewBottom + size.height * 0.5) : -1;
  const atEnd = viewBottom >= layout.total - 2 && viewTop > 0;
  const currentPage = pageCount ? (atEnd ? pageCount : pageAt(layout.tops, viewTop + size.height / 3) + 1) : 0;

  const goToPage = useCallback(
    (page: number) => {
      const el = scrollRef.current;
      const index = Math.min(pageCount, Math.max(1, Math.round(page))) - 1;
      if (el && index >= 0) el.scrollTop = layout.tops[index] - PADDING / 2;
    },
    [layout, pageCount, scrollRef],
  );
  const navigate = useCallback((index: number) => goToPage(index + 1), [goToPage]);

  usePublishControls(
    doc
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
          goToPage,
          pageNoun: 'Page',
        }
      : {},
  );

  const submitPassword = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const value = new FormData(event.currentTarget).get('password');
    setPassword(typeof value === 'string' ? value : '');
  };


  return (
    <div ref={scrollRef} className="uv-pdf" tabIndex={0} aria-label="PDF document">
      {passwordPrompt ? (
        <div className="uv-panel">
          <form className="uv-password" onSubmit={submitPassword}>
            <div className="uv-panel-title">This PDF is password protected</div>
            {passwordPrompt === 'wrong' && <div className="uv-error-text">That password is not correct.</div>}
            <input name="password" type="password" autoFocus aria-label="Password" placeholder="Password" />
            <button type="submit" className="uv-button">
              Open
            </button>
          </form>
        </div>
      ) : (
        !doc && <LoadingPanel label="Opening PDF…" />
      )}
      {doc && (
        <div className="uv-pdf-content" style={{ height: layout.total, width: layout.contentWidth }}>
          {Array.from({ length: Math.max(0, last - first + 1) }, (_, i) => {
            const index = first + i;
            return (
              <PdfPage
                key={index}
                doc={doc}
                index={index}
                scale={scale}
                rotation={rotation}
                top={layout.tops[index]}
                left={Math.max(PADDING, (layout.contentWidth - layout.widths[index]) / 2)}
                width={layout.widths[index]}
                height={layout.heights[index]}
                deferred={zooming}
                onNavigate={navigate}
              />
            );
          })}
        </div>
      )}
    </div>
  );
}
