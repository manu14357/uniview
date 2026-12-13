import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useElementSize, useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { sanitizeTree } from '../../utils/sanitize';
import { normalizeDocxUnits } from './normalizeUnits';

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 4;
const clamp = (zoom: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));

export default function DocxRenderer({ data, initialPage, onReady, onFail }: RendererProps) {
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const bodyRef = useRef<HTMLDivElement>(null);
  const styleRef = useRef<HTMLDivElement>(null);
  const [pages, setPages] = useState<HTMLElement[]>([]);
  const [pageWidth, setPageWidth] = useState(0);
  const [fitWidth, setFitWidth] = useState(true);
  const [customZoom, setCustomZoom] = useState(1);
  const [page, setPage] = useState(1);
  const [ready, setReady] = useState(false);
  const callbacks = useLatest({ onReady, onFail });

  useEffect(() => {
    const body = bodyRef.current;
    const styles = styleRef.current;
    if (!body || !styles) return;
    let cancelled = false;
    (async () => {
      const { renderAsync } = await import('docx-preview');
      const docx = await normalizeDocxUnits(data.slice(0));
      if (cancelled) return;
      await renderAsync(docx, body, styles, {
        className: 'uv-docx',
        inWrapper: true,
        breakPages: true,
        ignoreLastRenderedPageBreak: false,
        renderHeaders: true,
        renderFooters: true,
        renderFootnotes: true,
        renderEndnotes: true,
        renderAltChunks: false,
        renderComments: false,
        useBase64URL: true,
        experimental: true,
      });
      if (cancelled) return;
      sanitizeTree(body);
      const sections = Array.from(body.querySelectorAll<HTMLElement>('section.uv-docx'));
      setPages(sections);
      setReady(true);
      setPageWidth(sections.reduce((max, s) => Math.max(max, s.offsetWidth), 0));
      callbacks.current.onReady({ pageCount: Math.max(1, sections.length) });
    })().catch((cause: unknown) => {
      if (cancelled) return;
      callbacks.current.onFail({
        code: 'PARSE_FAILED',
        message:
          cause instanceof Error
            ? `This Word document could not be read: ${cause.message}`
            : 'This Word document could not be read.',
        format: 'docx',
        cause,
      });
    });
    return () => {
      cancelled = true;
      body.replaceChildren();
      styles.replaceChildren();
    };
  }, [data, callbacks]);

  const zoom = fitWidth && pageWidth && size.width ? clamp(Math.min(1.5, (size.width - 48) / pageWidth)) : customZoom;

  // Scroll to the requested first page.
  const initialDone = useRef(false);
  useLayoutEffect(() => {
    if (initialDone.current || !pages.length) return;
    initialDone.current = true;
    const target = pages[Math.min(pages.length, Math.max(1, initialPage)) - 1];
    if (initialPage > 1 && target) target.scrollIntoView({ block: 'start' });
  }, [pages, initialPage]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el || pages.length < 2) return;
    let frame = 0;
    const update = () => {
      frame = 0;
      const line = el.getBoundingClientRect().top + el.clientHeight / 3;
      let current = 1;
      pages.forEach((section, i) => {
        if (section.getBoundingClientRect().top <= line) current = i + 1;
      });
      setPage(current);
    };
    const onScroll = () => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    el.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      el.removeEventListener('scroll', onScroll);
      cancelAnimationFrame(frame);
    };
  }, [pages, scrollRef]);

  const zoomTo = useCallback((next: number) => {
    setFitWidth(false);
    setCustomZoom(clamp(next));
  }, []);

  const goToPage = useCallback(
    (n: number) => {
      const target = pages[Math.min(pages.length, Math.max(1, Math.round(n))) - 1];
      target?.scrollIntoView({ block: 'start' });
      setPage(Math.min(pages.length, Math.max(1, Math.round(n))));
    },
    [pages],
  );

  usePublishControls(
    ready
      ? {
          zoom,
          zoomIn: () => zoomTo(zoom * 1.2),
          zoomOut: () => zoomTo(zoom / 1.2),
          fit: () => (fitWidth ? zoomTo(1) : setFitWidth(true)),
          fitLabel: fitWidth ? 'Actual size' : 'Fit width',
          page,
          pageCount: Math.max(1, pages.length),
          goToPage,
          pageNoun: 'Page',
        }
      : {},
  );

  return (
    <div ref={scrollRef} className="uv-docx-scroll" tabIndex={0} aria-label="Word document">
      {!ready && <LoadingPanel label="Laying out document…" />}
      <div ref={styleRef} hidden />
      <div ref={bodyRef} className="uv-docx-body" style={{ zoom }} />
    </div>
  );
}
