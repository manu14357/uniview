import { useLayoutEffect, useRef } from 'react';
import { usePublishControls } from '../core/controls';
import type { SavedImage } from '../preview/picture';
import { CubeIcon } from './icons';
import { ToolButton } from './Toolbar';

interface SavedPictureProps {
  /** `null` when the file holds none. */
  picture: SavedImage | null;
  /** The file holds none, but one is on its way. */
  isDrawing?: boolean;
  /** The file holds none, and is too large to draw one from. */
  isTooLarge?: boolean;
  /** The button is in the toolbar, or else on the picture. */
  hasToolbar: boolean;
  /** The picture, or that there is none, is on screen. */
  onShown?: () => void;
  /** Show the model itself. Left out while that is under way. */
  onOpen?: () => void;
  /** The model is likely to be opened soon. */
  onIntent?: () => void;
}

/** Larger than this, a picture shows little but its pixels. */
const MOST_ENLARGED = 4;

function Picture({ image, content }: SavedImage) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const { x, y, width, height } = content;
  // Drawn as it was decoded: an <img> would decode it a second time.
  useLayoutEffect(() => {
    canvasRef.current?.getContext('2d')?.drawImage(image, -x, -y);
  }, [image, x, y]);
  const style = { maxWidth: width * MOST_ENLARGED, maxHeight: height * MOST_ENLARGED };
  return <canvas ref={canvasRef} width={width} height={height} style={style} role="img" aria-label="Preview" />;
}

/** The picture that a CAD program saved in a part or assembly, or one drawn in its place, and the way to the model itself. */
export function SavedPicture({ picture, isDrawing = false, isTooLarge = false, hasToolbar, onShown, onOpen, onIntent }: SavedPictureProps) {
  useLayoutEffect(() => onShown?.(), [picture, onShown]);
  const button = onOpen && (
    <ToolButton label="Open 3D model" className="uv-open-model" onClick={onOpen} onPointerEnter={onIntent} onFocus={onIntent}>
      <CubeIcon />
    </ToolButton>
  );
  usePublishControls({ tools: button });
  return (
    <div className="uv-saved" style={{ background: picture?.background }}>
      {picture ? (
        <Picture {...picture} />
      ) : (
        <div className="uv-saved-none" role="status">
          {isDrawing ? <div className="uv-spinner" aria-hidden="true" /> : <CubeIcon size={40} />}
          <span>{isDrawing ? 'Drawing a preview…' : isTooLarge ? 'This file is too large for a preview. Open the 3D model to see it.' : 'No preview picture in this file'}</span>
        </div>
      )}
      {!hasToolbar && button}
    </div>
  );
}
