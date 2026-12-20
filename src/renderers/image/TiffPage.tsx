import { useEffect, useRef, useState } from 'react';
import { useLatest } from '../../core/hooks';
import { shrinkFor, type Area, type TiffPicture } from './protocol';
import { WHOLE_PAGE_PIXELS, type TiffFile } from './tiffClient';
import { covers, pieceAround } from './viewArea';

interface TiffPageProps {
  file: TiffFile;
  /** From 0. */
  page: number;
  /** Screen pixels for a pixel of the page. */
  zoom: number;
  /** The part of the page that can be seen, in its pixels. */
  visible: Area | null;
  onShown: (page: number, damaged: boolean) => void;
  onProblem: (message: string) => void;
}

function paint(canvas: HTMLCanvasElement | null, { width, height, rgba }: TiffPicture) {
  if (!canvas) return;
  canvas.width = width;
  canvas.height = height;
  canvas.getContext('2d')?.putImageData(new ImageData(rgba, width, height), 0, 0);
}

const explain = (cause: unknown) => (cause instanceof Error ? cause.message : 'This page could not be read.');

/**
 * A page of a TIFF file. It is drawn whole first, smaller when it is large;
 * then the part on screen is drawn again as sharp as the screen can show it.
 */
export function TiffPage({ file, page, zoom, visible, onShown, onProblem }: TiffPageProps) {
  const whole = useRef<HTMLCanvasElement>(null);
  const detail = useRef<HTMLCanvasElement>(null);
  /** What the detail canvas shows. */
  const drawn = useRef<TiffPicture | null>(null);
  const [shown, setShown] = useState<{ page: number; shrink: number } | null>(null);
  const callbacks = useLatest({ onShown, onProblem });
  const { width, height } = file.info.pages[page];

  useEffect(() => {
    const leaving = new AbortController();
    const show = (picture: TiffPicture) => {
      if (leaving.signal.aborted) return;
      paint(whole.current, picture);
      drawn.current = null;
      detail.current!.style.visibility = 'hidden';
      setShown({ page, shrink: picture.shrink });
      callbacks.current.onShown(page, picture.damaged);
    };
    if (page === 0) show(file.first);
    else {
      file.draw(page, { x: 0, y: 0, width, height }, shrinkFor({ width, height }, WHOLE_PAGE_PIXELS), leaving.signal).then(
        show,
        (cause: unknown) => !leaving.signal.aborted && callbacks.current.onProblem(explain(cause)),
      );
    }
    return () => leaving.abort();
  }, [file, page, width, height, callbacks]);

  let shrink = 1;
  while (shrink * 2 * zoom * (globalThis.devicePixelRatio || 1) <= 1) shrink *= 2;
  const needsDetail = !!visible && shown?.page === page && shrink < shown.shrink;
  useEffect(() => {
    if (!needsDetail || !visible) {
      detail.current!.style.visibility = 'hidden';
      drawn.current = null;
      return;
    }
    if (drawn.current?.shrink === shrink && covers(drawn.current.area, visible)) return;
    const leaving = new AbortController();
    const timer = setTimeout(() => {
      file.draw(page, pieceAround(visible, { width, height }, shrink), shrink, leaving.signal).then(
        (picture) => {
          const canvas = detail.current;
          if (leaving.signal.aborted || !canvas) return;
          paint(canvas, picture);
          drawn.current = picture;
          const { area } = picture;
          const percent = (part: number, all: number) => `${(part / all) * 100}%`;
          canvas.style.left = percent(area.x, width);
          canvas.style.top = percent(area.y, height);
          canvas.style.width = percent(area.width, width);
          canvas.style.height = percent(area.height, height);
          canvas.style.visibility = 'visible';
        },
        () => undefined, // the whole page stays, less sharp
      );
    }, 60);
    return () => {
      clearTimeout(timer);
      leaving.abort();
    };
  });

  return (
    <>
      <canvas ref={whole} />
      <canvas ref={detail} />
    </>
  );
}
