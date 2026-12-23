import { useLayoutEffect, useRef } from 'react';
import { CubeIcon } from './icons';

interface SavedPictureProps {
  /** `null` when the file holds none. */
  picture: ImageBitmap | null;
  /** The picture, or that there is none, is on screen. */
  onShown?: () => void;
  /** Show the model itself. Left out while that is under way. */
  onOpen?: () => void;
  /** The model is likely to be opened soon. */
  onIntent?: () => void;
}

/** The picture that a CAD program saved in a part or assembly, and the way to the model itself. */
export function SavedPicture({ picture, onShown, onOpen, onIntent }: SavedPictureProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  // Drawn as it was decoded: an <img> would decode it a second time.
  useLayoutEffect(() => {
    if (picture) canvasRef.current?.getContext('2d')?.drawImage(picture, 0, 0);
    onShown?.();
  }, [picture, onShown]);
  return (
    <div className="uv-saved">
      {picture ? (
        <canvas ref={canvasRef} width={picture.width} height={picture.height} role="img" aria-label="Preview" />
      ) : (
        <div className="uv-saved-none">
          <CubeIcon size={40} />
          <span>No preview picture in this file</span>
        </div>
      )}
      {onOpen && (
        <button type="button" className="uv-button uv-saved-open" onClick={onOpen} onPointerEnter={onIntent} onFocus={onIntent}>
          <CubeIcon /> Open 3D model
        </button>
      )}
    </div>
  );
}
