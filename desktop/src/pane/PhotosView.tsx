import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { Entry } from '../entry';
import { kindOf } from '../kinds';
import { plural } from '../state/formats';
import { Badge } from '../Tile';
import type { GridSize } from '../types';
import { attributesOf, Name, type CellProps, type Look } from './cells';
import { textScale } from './columns';
import { FilmIcon } from './icons';
import { FOLDERS } from './months';
import { canHavePicture, loadPicture, shapeOf, showKept } from './photos';
import { Scroller } from './Scroller';
import { cellOf, scrollerOf, type ViewProps } from './views';
import { layOutWall, USUAL_SHAPE } from './wall';

/** About so high is a line of pictures. */
const HEIGHTS: Record<GridSize, number> = { small: 110, medium: 170, large: 250, huge: 370 };
/** A line can be a little higher than it should be, and its pictures are still sharp. */
const SPARE = 1.25;
const CARD = { width: 210, height: 42 };
const SPACE = 6;
const EDGE = 12;
/** What only passes by is not read. */
const PASSING_MS = 70;
/** The lines are put in order again after so long, for all pictures that came since. */
const SETTLE_MS = 180;

interface PhotoProps extends CellProps {
  /** So many pixels high the picture is made. */
  pixels: number;
  /** Its proportions are known now. */
  onShape: () => void;
}

/** The small picture of a photo or a video, made when it comes onto the screen and released when it leaves it. */
function Shown({ entry, look, pixels, onShape }: { entry: Entry; look: Look; pixels: number; onShape: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [state, setState] = useState<'waiting' | 'there' | 'none'>('waiting');
  const { path, modified } = entry;
  const isWanted = look.hasThumbnails && canHavePicture(entry);
  // Before it is drawn: one that is still there is never missing for a moment.
  useLayoutEffect(() => {
    if (!isWanted) return setState('none');
    const element = canvas.current!;
    const draw = (image: ImageBitmap) => {
      element.width = image.width;
      element.height = image.height;
      element.getContext('2d')?.drawImage(image, 0, 0);
      setState('there');
    };
    if (showKept(entry, pixels, draw)) return;
    const controller = new AbortController();
    const { signal } = controller;
    const timer = setTimeout(
      () =>
        loadPicture(entry, pixels, draw, signal).then(
          (isNew) => isNew && onShape(),
          () => signal.aborted || setState('none'),
        ),
      PASSING_MS,
    );
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [path, modified, isWanted, pixels, onShape]); // eslint-disable-line react-hooks/exhaustive-deps -- the rest of an entry changes nothing here
  useEffect(() => {
    const element = canvas.current!;
    // Its pixels are given back at once, and not when the browser comes to it.
    return () => void (element.width = 0);
  }, []);
  return (
    <>
      <canvas ref={canvas} hidden={state !== 'there'} />
      {state === 'none' && <Badge name={entry.name} isFolder={false} size="large" />}
    </>
  );
}

const Photo = memo(function Photo({ pixels, onShape, ...props }: PhotoProps) {
  const { entry, look, naming, isSelected, place } = props;
  const isVideo = kindOf(entry.name).group === 'video';
  return (
    // Videos are not paler here: this view is for them too.
    <div className="photo" {...attributesOf(props)} data-dim={undefined} data-plain={!look.hasThumbnails || !canHavePicture(entry) || undefined}>
      <span className="tile photo-picture" draggable={!isSelected && !naming}>
        <Shown entry={entry} look={look} pixels={pixels} onShape={onShape} />
      </span>
      {isVideo && (
        <span className="photo-film" role="img" aria-label="Video">
          <FilmIcon size={14} />
        </span>
      )}
      <span className="photo-words">
        <Name entry={entry} look={look} naming={naming} className="photo-name" />
        {place && !naming && <span className="photo-place">{place}</span>}
      </span>
    </div>
  );
});

const FolderCard = memo(function FolderCard(props: CellProps) {
  const { entry, look, naming, isSelected } = props;
  return (
    <div className="photo-folder" {...attributesOf(props)}>
      <span className="pane-hold" draggable={!isSelected && !naming}>
        <Badge name={entry.name} isFolder />
        <Name entry={entry} look={look} naming={naming} className="photo-folder-name" />
      </span>
    </div>
  );
});

interface PhotosViewProps extends ViewProps {
  /** Files that are neither a picture nor a video. */
  leftOut: number;
  /** There is nothing for the wall here, whatever is looked for. */
  isBare: boolean;
}

/** Pictures and videos as a wall, each in its own proportions, below the folders. */
export function PhotosView({ leftOut, isBare, ...props }: PhotosViewProps) {
  const { order, sections, settings, scroller, view, onView, children } = props;
  const scale = textScale(settings);
  const height = HEIGHTS[view.gridSize];
  const pixels = Math.round(height * SPARE * Math.min(window.devicePixelRatio || 1, 2));
  /** Counts up when more proportions are known. */
  const [turn, setTurn] = useState(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onShape = useCallback(() => {
    timer.current ??= setTimeout(() => {
      timer.current = null;
      setTurn((count) => count + 1);
    }, SETTLE_MS);
  }, []);
  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
      timer.current = null;
    },
    [],
  );

  const flowOf = useCallback(
    (width: number) =>
      layOutWall(sections, {
        width,
        height,
        space: SPACE,
        heading: Math.round(34 * scale),
        gap: 16,
        edge: EDGE,
        cards: { key: FOLDERS, width: Math.round(CARD.width * scale), height: Math.round(CARD.height * scale) },
        shapeOf: (index) => shapeOf(order[index]) ?? USUAL_SHAPE,
      }),
    [sections, order, height, scale, turn], // eslint-disable-line react-hooks/exhaustive-deps -- with each turn more shapes are known
  );

  const showAll = () => onView({ view: 'details' });
  const others = `${leftOut === 1 ? 'One other file is' : `${plural(leftOut, 'other file')} are`} not shown here.`;
  return (
    <Scroller
      ref={scroller}
      {...scrollerOf(props)}
      className="pane-wall"
      flowOf={flowOf}
      renderCell={(index, box) => {
        const entry = order[index];
        const cell = cellOf(props, index, box);
        return entry.isFolder ? <FolderCard key={entry.path} {...cell} /> : <Photo key={entry.path} {...cell} pixels={pixels} onShape={onShape} />;
      }}
    >
      {leftOut > 0 && isBare ? (
        <div className="nothing" role="status">
          <strong>No photos or videos here</strong>
          <span>{others}</span>
          <ShowAll onShow={showAll} isButton />
        </div>
      ) : leftOut > 0 && order.length > 0 ? (
        <p className="photos-others">
          {others} <ShowAll onShow={showAll} />
        </p>
      ) : (
        children
      )}
    </Scroller>
  );
}

function ShowAll({ onShow, isButton = false }: { onShow: () => void; isButton?: boolean }) {
  return (
    <button
      type="button"
      className={isButton ? 'button' : 'link'}
      onClick={(event) => {
        // A click on the free room would take the selection away.
        event.stopPropagation();
        onShow();
      }}
    >
      Show all files
    </button>
  );
}
