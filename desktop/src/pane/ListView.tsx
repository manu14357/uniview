import { memo, useCallback, useMemo } from 'react';
import { Badge } from '../Tile';
import { attributesOf, Name, type CellProps } from './cells';
import { rowHeight, textScale } from './columns';
import type { Flow } from './layout';
import { Scroller } from './Scroller';
import { cellOf, scrollerOf, type ViewProps } from './views';

const LEAST = 160;
const MOST = 380;
/** About as wide as a letter is, and what stands beside the name. */
const LETTER = 7.1;
const BESIDE = 66;
const EDGE = 8;

export const SmallRow = memo(function SmallRow(props: CellProps) {
  const { entry, look, place, naming, isSelected } = props;
  return (
    <div className="row pane-row pane-row-small" {...attributesOf(props)}>
      <span className="pane-cell-name">
        <span className="pane-hold" draggable={!isSelected && !naming}>
          <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
          <Name entry={entry} look={look} naming={naming} className="row-name" />
        </span>
        {place && <span className="row-place">{place}</span>}
      </span>
    </div>
  );
});

/** Only the names, in columns that go on to the right. */
export function ListView(props: ViewProps) {
  const { order, sections, settings, scroller } = props;
  const hasHeadings = sections.some(({ label }) => label);
  const row = rowHeight(settings);
  const scale = textScale(settings);
  const width = useMemo(() => {
    const longest = order.reduce((most, { name }) => Math.max(most, name.length), 0);
    return Math.round(Math.min(Math.max(longest * LETTER * scale + BESIDE, LEAST), MOST));
  }, [order, scale]);
  const flowOf = useCallback(
    (_: number, page: number): Flow => {
      const heading = Math.round(30 * scale);
      const inside = page - 2 * EDGE - (hasHeadings ? heading : 0);
      return { isDown: false, across: Math.max(1, Math.floor(inside / row)), width, height: row, heading, gap: 18, edge: EDGE, side: EDGE };
    },
    [row, scale, width, hasHeadings],
  );
  return <Scroller ref={scroller} {...scrollerOf(props)} className="pane-list" flowOf={flowOf} renderCell={(index, box) => <SmallRow key={order[index].path} {...cellOf(props, index, box)} />} />;
}
