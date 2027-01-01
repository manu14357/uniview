import { memo, useLayoutEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent } from 'react';
import { formatSize, plural } from '../state/formats';
import type { Point } from '../types';
import type { UsageNode } from './api';
import { tilesOf, type Tile } from './tiles';
import { formatShare, groupOf, isRest, labelOf, shareOf } from './tree';

interface TreemapProps {
  folder: UsageNode;
  chosen: string | null;
  onInto: (folder: UsageNode) => void;
  onChoose: (node: UsageNode) => void;
  onMenu: (at: Point, node: UsageNode) => void;
}

const NAME = { width: 42, height: 17 };
const TWO_LINES = 34;

const Boxes = memo(function Boxes({ tiles, chosen }: { tiles: readonly Tile[]; chosen: string | null }) {
  return tiles.map(({ node, box, level, isOpen }, at) => (
    <div key={`${level} ${at}`} className="usage-tile" data-tile={at} data-group={groupOf(node)} data-open={isOpen || undefined} data-chosen={(node.path !== '' && node.path === chosen) || undefined} style={box}>
      {box.width >= NAME.width && box.height >= NAME.height && (
        <span className="usage-tile-name">
          <span>{labelOf(node)}</span>
          {(isOpen || box.height >= TWO_LINES) && <span className="usage-tile-size">{formatSize(node.size)}</span>}
        </span>
      )}
    </div>
  ));
});

/** What is in a folder as boxes, each as large as the room that it takes. */
export function Treemap({ folder, chosen, onInto, onChoose, onMenu }: TreemapProps) {
  const map = useRef<HTMLDivElement>(null);
  const tip = useRef<HTMLDivElement>(null);
  const pointer = useRef<Point>({ x: 0, y: 0 });
  const [room, setRoom] = useState({ width: 0, height: 0 });
  const [pointed, setPointed] = useState<UsageNode | null>(null);
  const tiles = useMemo(() => tilesOf(folder, room.width, room.height), [folder, room]);

  useLayoutEffect(() => {
    const element = map.current!;
    const measure = () => {
      const { clientWidth: width, clientHeight: height } = element;
      setRoom((now) => (now.width === width && now.height === height ? now : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const nodeAt = (event: MouseEvent): UsageNode | null => {
    const at = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-tile]')?.dataset.tile : undefined;
    return at === undefined ? null : (tiles[Number(at)]?.node ?? null);
  };
  /** Beside the pointer, and never outside of the map. */
  const place = () => {
    const element = tip.current;
    if (!element || !map.current) return;
    const { clientWidth, clientHeight } = map.current;
    const { x, y } = pointer.current;
    const left = x + 16 + element.offsetWidth > clientWidth ? x - 12 - element.offsetWidth : x + 16;
    const top = Math.min(y + 16, clientHeight - element.offsetHeight - 4);
    element.style.transform = `translate(${Math.max(left, 4)}px, ${Math.max(top, 4)}px)`;
  };
  useLayoutEffect(place, [pointed]);
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const { left, top } = event.currentTarget.getBoundingClientRect();
    pointer.current = { x: event.clientX - left, y: event.clientY - top };
    setPointed(nodeAt(event));
    place();
  };

  return (
    <div
      ref={map}
      className="usage-map"
      // The list beside it says the same, and can be used with the keyboard.
      aria-hidden="true"
      onPointerMove={onPointerMove}
      onPointerLeave={() => setPointed(null)}
      onClick={(event) => {
        const node = nodeAt(event);
        if (!node || isRest(node)) return;
        if (node.isFolder) onInto(node);
        else onChoose(node);
      }}
      onContextMenu={(event) => {
        event.preventDefault();
        const node = nodeAt(event);
        if (node && !isRest(node)) onMenu({ x: event.clientX, y: event.clientY }, node);
      }}
    >
      <Boxes tiles={tiles} chosen={chosen} />
      {pointed && (
        <div ref={tip} className="usage-tip">
          <strong>{labelOf(pointed)}</strong>
          <span>
            {formatSize(pointed.size)} · {formatShare(shareOf(pointed, folder))} of this folder
          </span>
          {(pointed.isFolder || isRest(pointed)) && <span>{[plural(pointed.files, 'file'), plural(pointed.folders, 'folder')].join(', ')}</span>}
        </div>
      )}
    </div>
  );
}
