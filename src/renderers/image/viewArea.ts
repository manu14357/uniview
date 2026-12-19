import type { Area } from './protocol';

/** Where the picture is in its window: the middle of the one from the middle of the other, in screen pixels. */
export interface View {
  zoom: number;
  x: number;
  y: number;
}

interface Size {
  width: number;
  height: number;
}

/** The part of a picture that can be seen, in its own pixels; `rotation` is 0, 90, 180 or 270. */
export function visibleArea(window: Size, picture: Size, { zoom, x, y }: View, rotation: number): Area | null {
  const isTurned = rotation % 180 !== 0;
  // Half the window and the middle of it, in the picture's pixels and directions.
  const [halfWidth, halfHeight] = [window.width / 2 / zoom, window.height / 2 / zoom];
  const [across, down] = isTurned ? [halfHeight, halfWidth] : [halfWidth, halfHeight];
  const [dx, dy] = [-x / zoom, -y / zoom];
  const [mx, my] = rotation === 90 ? [dy, -dx] : rotation === 180 ? [-dx, -dy] : rotation === 270 ? [-dy, dx] : [dx, dy];
  const left = Math.max(0, picture.width / 2 + mx - across);
  const top = Math.max(0, picture.height / 2 + my - down);
  const right = Math.min(picture.width, picture.width / 2 + mx + across);
  const bottom = Math.min(picture.height, picture.height / 2 + my + down);
  return right > left && bottom > top ? { x: left, y: top, width: right - left, height: bottom - top } : null;
}

/**
 * The piece of a page to draw so that `visible` is sharp and there is some room
 * to move before the next one is needed. Pieces start at multiples of `shrink`.
 */
export function pieceAround(visible: Area, page: Size, shrink: number): Area {
  const side = (start: number, length: number, most: number) => {
    const room = length / 4;
    const from = Math.max(0, Math.floor((start - room) / shrink) * shrink);
    const to = Math.min(most, Math.ceil((start + length + room) / shrink) * shrink);
    return [from, to - from];
  };
  const [x, width] = side(visible.x, visible.width, page.width);
  const [y, height] = side(visible.y, visible.height, page.height);
  return { x, y, width, height };
}

/** Whether `outer` covers `inner`, up to a pixel. */
export function covers(outer: Area, inner: Area): boolean {
  return (
    outer.x <= inner.x + 1 &&
    outer.y <= inner.y + 1 &&
    outer.x + outer.width >= inner.x + inner.width - 1 &&
    outer.y + outer.height >= inner.y + inner.height - 1
  );
}
