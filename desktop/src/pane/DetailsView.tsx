import { memo, useCallback, type CSSProperties } from 'react';
import { Badge } from '../Tile';
import type { SortKey } from '../types';
import { attributesOf, Name, shownName, textOf, type CellProps } from './cells';
import { LABELS, LEAST_WIDTH, rowHeight, templateOf, textScale } from './columns';
import { Heads } from './Heads';
import type { Flow } from './layout';
import { Scroller } from './Scroller';
import { cellOf, scrollerOf, type ViewProps } from './views';

const HEADS = 32;
/** The longest of so many decide about the width of a column: to measure a letter takes its time. */
const MOST_MEASURED = 300;
/** Beside the text: the kind of the file and the room around it. */
const BESIDE_NAME = 58;
const WIDEST_FIT = 800;

const DetailsRow = memo(function DetailsRow(props: CellProps) {
  const { entry, look, place, size, naming, isSelected } = props;
  return (
    <div className="row pane-row" {...attributesOf(props)}>
      <span className="pane-cell-name">
        <span className="pane-hold" draggable={!isSelected && !naming}>
          <Badge name={entry.name} isFolder={entry.isFolder} of={entry} />
          <Name entry={entry} look={look} naming={naming} className="row-name" />
        </span>
        {place && <span className="row-place">{place}</span>}
      </span>
      {look.columns.map((column) => (
        <span key={column} className={column === 'size' ? 'pane-number' : undefined}>
          {textOf(column, entry, look, size)}
        </span>
      ))}
    </div>
  );
});

/** Files in rows, with what is known about them in columns. */
export function DetailsView(props: ViewProps) {
  const { order, look, settings, onSettings, view, onView, sizes, placeOf, scroller, showMenu } = props;
  const row = rowHeight(settings);
  const heading = Math.round(32 * textScale(settings));
  const flowOf = useCallback((): Flow => ({ isDown: true, across: 1, width: 0, height: row, heading, gap: 8, edge: 4, side: 8 }), [row, heading]);
  const { template, least } = templateOf(settings.columns, settings.columnWidths);

  const fit = (column: SortKey): number => {
    const context = document.createElement('canvas').getContext('2d');
    const page = document.querySelector('.pane-scroll');
    if (!context || !page) return settings.columnWidths[column];
    const { font } = getComputedStyle(page);
    context.font = font;
    const texts = order.map((entry) => (column === 'name' ? shownName(entry, look.showsExtensions) + (placeOf(entry) && `   ${placeOf(entry)}`) : textOf(column, entry, look, sizes.get(entry.path))));
    const longest = [LABELS[column] + ' ²↓', ...new Set(texts)].sort((a, b) => b.length - a.length).slice(0, MOST_MEASURED);
    const width = Math.max(...longest.map((text) => context.measureText(text).width));
    return Math.min(Math.max(Math.ceil(width) + (column === 'name' ? BESIDE_NAME : 6), LEAST_WIDTH), WIDEST_FIT);
  };

  return (
    <Scroller
      ref={scroller}
      {...scrollerOf(props)}
      className="pane-details"
      flowOf={flowOf}
      headHeight={HEADS}
      heads={<Heads settings={settings} onSettings={onSettings} view={view} onView={onView} fit={fit} showMenu={showMenu} />}
      style={{ '--pane-columns': template, '--pane-least': `${least}px` } as CSSProperties}
      renderCell={(index, box) => <DetailsRow key={order[index].path} {...cellOf(props, index, box)} />}
    />
  );
}
