import { memo, useEffect, useRef, useState } from 'react';
import type { PDFDocumentProxy, RenderTask, TextLayer } from 'pdfjs-dist';
import { loadPdfJs, outputScale } from './pdfjs';

interface LinkBox {
  key: string;
  left: number;
  top: number;
  width: number;
  height: number;
  url?: string;
  page?: number;
}

interface PdfPageProps {
  doc: PDFDocumentProxy;
  index: number;
  /** CSS pixels per PDF point. */
  scale: number;
  rotation: number;
  top: number;
  left: number;
  width: number;
  height: number;
  /** Re-render after a short pause, so rapid zooming stays smooth. */
  deferred: boolean;
  onNavigate: (pageIndex: number) => void;
}

const SAFE_URL = /^(https?:|mailto:)/i;

async function resolveDestination(doc: PDFDocumentProxy, dest: unknown): Promise<number | undefined> {
  const explicit = typeof dest === 'string' ? await doc.getDestination(dest) : dest;
  if (!Array.isArray(explicit) || explicit.length === 0) return undefined;
  const target = explicit[0];
  if (typeof target === 'number') return target;
  if (target && typeof target === 'object') return doc.getPageIndex(target as { num: number; gen: number });
  return undefined;
}

/** One PDF page: a canvas, a selectable text layer and clickable links. */
export const PdfPage = memo(function PdfPage({
  doc,
  index,
  scale,
  rotation,
  top,
  left,
  width,
  height,
  deferred,
  onNavigate,
}: PdfPageProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [links, setLinks] = useState<LinkBox[]>([]);
  const [rendered, setRendered] = useState(false);

  useEffect(() => {
    let cancelled = false;
    let renderTask: RenderTask | null = null;
    let textLayer: TextLayer | null = null;

    const run = async () => {
      const [pdfjs, page] = await Promise.all([loadPdfJs(), doc.getPage(index + 1)]);
      if (cancelled) return;
      const viewport = page.getViewport({ scale, rotation: (page.rotate + rotation) % 360 });
      const ratio = outputScale(viewport.width, viewport.height, Math.min(window.devicePixelRatio || 1, 3));
      const canvas = document.createElement('canvas');
      canvas.className = 'uv-pdf-canvas';
      canvas.width = Math.max(1, Math.floor(viewport.width * ratio));
      canvas.height = Math.max(1, Math.floor(viewport.height * ratio));
      const context = canvas.getContext('2d', { alpha: false });
      if (!context) return;
      renderTask = page.render({
        canvasContext: context,
        viewport,
        transform: ratio === 1 ? undefined : [ratio, 0, 0, ratio, 0, 0],
      });
      await renderTask.promise;
      const host = hostRef.current;
      if (cancelled || !host) return;
      const previous = host.querySelector<HTMLCanvasElement>('canvas');
      if (previous) {
        previous.replaceWith(canvas);
        previous.width = 0;
        previous.height = 0;
      } else {
        host.prepend(canvas);
      }
      setRendered(true);

      host.style.setProperty('--scale-factor', String(viewport.scale));
      const textDiv = document.createElement('div');
      textDiv.className = 'uv-pdf-text';
      textLayer = new pdfjs.TextLayer({
        textContentSource: page.streamTextContent({ includeMarkedContent: true, disableNormalization: true }),
        container: textDiv,
        viewport,
      });
      const annotations = page.getAnnotations({ intent: 'display' }).catch(() => []);
      await textLayer.render();
      if (cancelled) return;
      const oldText = host.querySelector('.uv-pdf-text');
      if (oldText) oldText.replaceWith(textDiv);
      else canvas.after(textDiv);

      const boxes: LinkBox[] = [];
      for (const annotation of await annotations) {
        if (annotation.subtype !== 'Link') continue;
        const [x1, y1, x2, y2] = viewport.convertToViewportRectangle(annotation.rect);
        const box = {
          key: String(annotation.id),
          left: Math.min(x1, x2),
          top: Math.min(y1, y2),
          width: Math.abs(x2 - x1),
          height: Math.abs(y2 - y1),
        };
        if (typeof annotation.url === 'string' && SAFE_URL.test(annotation.url)) {
          boxes.push({ ...box, url: annotation.url });
        } else if (annotation.dest) {
          const target = await resolveDestination(doc, annotation.dest).catch(() => undefined);
          if (target !== undefined) boxes.push({ ...box, page: target });
        }
      }
      if (!cancelled) setLinks(boxes);
    };

    const timer = setTimeout(
      () => {
        run().catch((error: unknown) => {
          if ((error as { name?: string })?.name !== 'RenderingCancelledException' && !cancelled) {
            console.warn(`UniView: page ${index + 1} could not be drawn`, error);
          }
        });
      },
      deferred ? 150 : 0,
    );
    return () => {
      cancelled = true;
      clearTimeout(timer);
      renderTask?.cancel();
      textLayer?.cancel();
    };
    // `deferred` only shapes the timing of a render that other props trigger.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, index, scale, rotation]);

  // Release canvas memory as soon as the page leaves the window.
  useEffect(() => {
    const host = hostRef.current;
    return () => {
      host?.querySelectorAll('canvas').forEach((canvas) => {
        canvas.width = 0;
        canvas.height = 0;
      });
    };
  }, []);

  return (
    <div
      ref={hostRef}
      className={`uv-pdf-page${rendered ? '' : ' uv-pdf-page-pending'}`}
      style={{ top, left, width, height }}
      data-page-number={index + 1}
      aria-label={`Page ${index + 1}`}
      role="img"
    >
      {links.length > 0 && (
        <div className="uv-pdf-links">
          {links.map((link) =>
            link.url ? (
              <a
                key={link.key}
                href={link.url}
                target="_blank"
                rel="noopener noreferrer"
                title={link.url}
                style={{ left: link.left, top: link.top, width: link.width, height: link.height }}
              />
            ) : (
              <a
                key={link.key}
                href={`#page=${link.page! + 1}`}
                title={`Go to page ${link.page! + 1}`}
                onClick={(event) => {
                  event.preventDefault();
                  onNavigate(link.page!);
                }}
                style={{ left: link.left, top: link.top, width: link.width, height: link.height }}
              />
            ),
          )}
        </div>
      )}
    </div>
  );
});
