import { memo, useEffect, useRef, useState } from 'react';
import { covers, drawScale, partToDraw, pixels, turn } from './layout';
import { Work, type PageQueue } from './pageQueue';
import { fillTextLayer, guardSelection, LAYER_SCALE } from './textLayer';
import type { Box, PagedSource, PageLink, PageSize } from './types';

interface PageProps {
  source: PagedSource;
  queue: PageQueue;
  index: number;
  /** The page as the source describes it, without the turn of the viewer. */
  page: PageSize;
  zoom: number;
  /** Device pixels per CSS pixel of the screen. */
  dpr: number;
  rotation: number;
  top: number;
  left: number;
  /** On screen, turned. */
  width: number;
  height: number;
  /** The part of the page on screen, if any; only given while it is drawn on its own. */
  visible?: Box;
  noun: string;
  /** The zoom is still changing: draw when it has settled. */
  deferred: boolean;
  onNavigate: (index: number, y?: number) => void;
  /** The page was drawn, or cannot be. */
  onDrawn: (index: number) => void;
}

const SAFE_URL = /^(https?:|mailto:)/i;
const SETTLE_MS = 150;

function newCanvas(width: number, height: number, className: string): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.className = className;
  canvas.width = width;
  canvas.height = height;
  return canvas;
}

/** Give the memory back now rather than at the next garbage collection. */
function release(canvas: HTMLCanvasElement | null | undefined) {
  if (!canvas) return;
  canvas.remove();
  canvas.width = 0;
  canvas.height = 0;
}

/** The whole page, in full resolution unless that is too large. */
function useWholePage(
  { source, queue, index, page, deferred, onDrawn }: PageProps,
  width: number,
  height: number,
  scale: number,
) {
  const hostRef = useRef<HTMLDivElement>(null);
  const shown = useRef<HTMLCanvasElement | null>(null);
  const [state, setState] = useState<'pending' | 'drawn' | 'failed'>('pending');

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const controller = new AbortController();
    const { signal } = controller;
    let canvas: HTMLCanvasElement | null = null;
    const run = async () => {
      canvas = newCanvas(width, height, 'uv-page-canvas');
      // The first picture may build up on screen; a later one replaces the old when it is complete.
      if (!shown.current) host.prepend(canvas);
      try {
        await source.draw(index, canvas, { scale, left: 0, top: 0 }, signal);
        if (signal.aborted) return;
        if (shown.current) shown.current.before(canvas);
        release(shown.current);
        shown.current = canvas;
        setState('drawn');
      } catch (error) {
        if (signal.aborted) return;
        console.warn(`UniView: page ${index + 1} could not be drawn`, error);
        release(canvas);
        if (!shown.current) setState('failed');
      }
      onDrawn(index);
    };
    const start = () => queue.add({ index, work: Work.Draw, run, signal });
    const timer = deferred && shown.current ? setTimeout(start, SETTLE_MS) : void start();
    return () => {
      clearTimeout(timer);
      controller.abort();
      if (canvas !== shown.current) release(canvas);
    };
    // `deferred` only shapes the timing of a drawing that other values ask for.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, queue, index, page.version, width, height, onDrawn]);

  useEffect(
    () => () => {
      release(shown.current);
      shown.current = null;
    },
    [],
  );
  return { hostRef, state };
}

/** The part of a large page that is on screen, in full resolution. */
function useVisiblePart({ source, queue, index, page, zoom, dpr, visible, deferred }: PageProps, partial: boolean) {
  const hostRef = useRef<HTMLDivElement>(null);
  const shown = useRef<{ canvas: HTMLCanvasElement; part: Box; scale: number } | null>(null);
  const job = useRef<{ controller: AbortController; part: Box; scale: number } | null>(null);
  /** Goes up when a part was drawn, to look whether the reader has scrolled on since. */
  const [round, setRound] = useState(0);
  const scale = zoom * dpr;

  // Nothing drawn for this page before is right any more.
  useEffect(
    () => () => {
      job.current?.controller.abort();
      job.current = null;
      release(shown.current?.canvas);
      shown.current = null;
    },
    [source, index, page.version, partial],
  );

  useEffect(() => {
    const host = hostRef.current;
    if (!host || !partial || !visible) return;
    const needed = {
      x: visible.x * scale,
      y: visible.y * scale,
      width: visible.width * scale,
      height: visible.height * scale,
    };
    const good = (drawn: { part: Box; scale: number } | null) => drawn?.scale === scale && covers(drawn.part, needed, 2);
    if (good(shown.current) || good(job.current)) return;
    // While scrolling, let the part that is being drawn finish: it will be seen.
    if (job.current?.scale === scale) return;
    job.current?.controller.abort();
    const part = partToDraw(page, visible, scale);
    const controller = new AbortController();
    const { signal } = controller;
    const mine = { controller, part, scale };
    job.current = mine;
    const run = async () => {
      const canvas = newCanvas(part.width, part.height, 'uv-page-part');
      try {
        await source.draw(index, canvas, { scale, left: part.x, top: part.y }, signal);
        if (signal.aborted) return;
        const percent = (value: number, length: number) => `${(value / (length * scale)) * 100}%`;
        canvas.style.left = percent(part.x, page.width);
        canvas.style.top = percent(part.y, page.height);
        canvas.style.width = percent(part.width, page.width);
        canvas.style.height = percent(part.height, page.height);
        host.append(canvas);
        release(shown.current?.canvas);
        shown.current = { canvas, part, scale };
        setRound((n) => n + 1);
      } catch (error) {
        release(canvas);
        if (!signal.aborted) console.warn(`UniView: page ${index + 1} could not be drawn`, error);
      } finally {
        if (job.current === mine) job.current = null;
      }
    };
    const start = () => queue.add({ index, work: Work.Part, run, signal });
    const timer = deferred ? setTimeout(start, SETTLE_MS) : void start();
    signal.addEventListener('abort', () => clearTimeout(timer), { once: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source, queue, index, page, partial, scale, visible?.x, visible?.y, visible?.width, visible?.height, round]);
  return hostRef;
}

/** Text to select and links to follow; they scale with the page and are read once. */
function useTextAndLinks({ source, queue, index, page }: PageProps, drawn: boolean) {
  const textRef = useRef<HTMLDivElement>(null);
  const [links, setLinks] = useState<PageLink[]>([]);

  useEffect(() => {
    const layer = textRef.current;
    if (!layer || !drawn || (!source.text && !source.links)) return;
    const controller = new AbortController();
    const { signal } = controller;
    const run = async () => {
      const [text, found] = await Promise.all([source.text?.(index, signal), source.links?.(index, signal)]);
      if (signal.aborted) return;
      if (text) fillTextLayer(layer, text);
      setLinks((found ?? []).filter((link) => (link.url ? SAFE_URL.test(link.url) : link.page !== undefined)));
    };
    queue.add({
      index,
      work: Work.Text,
      signal,
      run: () =>
        run().catch((error: unknown) => {
          if (!signal.aborted) console.warn(`UniView: the text of page ${index + 1} could not be read`, error);
        }),
    });
    return () => controller.abort();
  }, [source, queue, index, page.version, drawn]);

  useEffect(() => (textRef.current ? guardSelection(textRef.current) : undefined), []);
  return { textRef, links };
}

/** One page: its picture, a selectable text layer and clickable links. */
export const Page = memo(function Page(props: PageProps) {
  const { index, page, zoom, dpr, rotation, top, left, width, height, noun, onNavigate } = props;
  const { scale, partial } = drawScale(page, zoom, dpr);
  // The canvas covers the pixels of the screen exactly, or the picture is blurred.
  const turned = rotation % 180 !== 0;
  const paperWidth = turned ? height : width;
  const paperHeight = turned ? width : height;
  const whole = partial
    ? { width: pixels(page.width, scale), height: pixels(page.height, scale) }
    : { width: pixels(paperWidth, dpr), height: pixels(paperHeight, dpr) };
  const { hostRef, state } = useWholePage(props, whole.width, whole.height, scale);
  const partRef = useVisiblePart(props, partial);
  const { textRef, links } = useTextAndLinks(props, state === 'drawn');
  const percent = (value: number, length: number) => `${(value / length) * 100}%`;

  return (
    <div
      className={`uv-page${state === 'pending' ? ' uv-page-pending' : ''}`}
      style={{ top, left, width, height }}
      data-page-number={index + 1}
      aria-label={`${noun} ${index + 1}`}
      role="group"
    >
      <div
        ref={hostRef}
        className="uv-page-paper"
        style={{ width: paperWidth, height: paperHeight, transform: turn(paperWidth, paperHeight, rotation) }}
      >
        <div ref={partRef} className="uv-page-parts" />
        {state === 'failed' && <div className="uv-page-failed">This {noun.toLowerCase()} could not be drawn.</div>}
        <div
          ref={textRef}
          className="uv-page-text"
          style={{
            width: page.width * LAYER_SCALE,
            height: page.height * LAYER_SCALE,
            transform: `scale(${zoom / LAYER_SCALE})`,
          }}
        />
        {links.length > 0 && (
          <div className="uv-page-links">
            {links.map((link, key) => {
              const style = {
                left: percent(link.x, page.width),
                top: percent(link.y, page.height),
                width: percent(link.width, page.width),
                height: percent(link.height, page.height),
              };
              if (link.url) {
                return (
                  <a key={key} href={link.url} target="_blank" rel="noopener noreferrer" title={link.url} aria-label={link.url} style={style} />
                );
              }
              const label = `Go to ${noun.toLowerCase()} ${link.page! + 1}`;
              return (
                <a
                  key={key}
                  href={`#page=${link.page! + 1}`}
                  title={label}
                  aria-label={label}
                  onClick={(event) => {
                    event.preventDefault();
                    onNavigate(link.page!, link.pageY);
                  }}
                  style={style}
                />
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
});
