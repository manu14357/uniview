import { memo, useCallback } from 'react';
import type { GridSize, ViewState } from '../types';
import { formatSize } from '../state/formats';
import { attributesOf, kindLabel, Name, Picture, type CellProps } from './cells';
import { textScale } from './columns';
import type { Flow } from './layout';
import { Scroller } from './Scroller';
import { cellOf, scrollerOf, type ViewProps } from './views';

/** How large a card is, and how much of its height the words take. */
const CARDS: Record<GridSize, { width: number; height: number; words: number }> = {
  small: { width: 96, height: 104, words: 26 },
  medium: { width: 176, height: 188, words: 46 },
  large: { width: 240, height: 244, words: 46 },
  huge: { width: 340, height: 330, words: 46 },
};
const SIDE = 10;

export const GRID_SIZES: [size: GridSize, label: string][] = [
  ['small', 'Small pictures'],
  ['medium', 'Medium pictures'],
  ['large', 'Large pictures'],
  ['huge', 'Huge pictures'],
];

const about = ({ entry, look, place, size }: CellProps) => {
  if (place) return place;
  if (!entry.isFolder) return `${kindLabel(entry)} · ${formatSize(entry.size, look.sizes)}`;
  return size ? `Folder · ${formatSize(size.size, look.sizes)}${size.isDone ? '' : '…'}` : 'Folder';
};

const Card = memo(function Card(props: CellProps) {
  const { entry, look, naming, isSelected, width } = props;
  const isHeld = !isSelected && !naming;
  return (
    <div className="card pane-card" {...attributesOf(props)}>
      <span className="pane-card-tile" draggable={isHeld}>
        <Picture entry={entry} look={look} />
      </span>
      <span className="pane-card-name" draggable={isHeld}>
        <Name entry={entry} look={look} naming={naming} className="card-name" />
      </span>
      {width >= 150 && <span className="card-about">{about(props)}</span>}
    </div>
  );
});

/** Files as pictures. */
export function GridView(props: ViewProps) {
  const { order, settings, scroller } = props;
  const { gridSize }: ViewState = props.view;
  const scale = textScale(settings);
  const flowOf = useCallback(
    (page: number): Flow => {
      const card = CARDS[gridSize];
      const inside = Math.max(page - 2 * SIDE, 1);
      const across = Math.max(1, Math.floor(inside / card.width));
      // What is left at the end of a line is shared out among its cards.
      const width = Math.max(Math.min(inside / across, page ? inside : card.width), 1);
      return { isDown: true, across, width, height: Math.round(card.height + card.words * (scale - 1)), heading: Math.round(34 * scale), gap: 14, edge: SIDE, side: SIDE };
    },
    [gridSize, scale],
  );
  return (
    <Scroller
      ref={scroller}
      {...scrollerOf(props)}
      className={`pane-grid pane-grid-${gridSize}`}
      flowOf={flowOf}
      renderCell={(index, box) => <Card key={order[index].path} {...cellOf(props, index, box)} />}
    />
  );
}
