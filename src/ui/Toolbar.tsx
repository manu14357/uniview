import { useEffect, useState, type ButtonHTMLAttributes, type ReactNode } from 'react';
import type { ControlsStore } from '../core/controls';
import { useControlsState } from '../core/controls';
import {
  ChevronLeftIcon,
  ChevronRightIcon,
  CollapseIcon,
  DownloadIcon,
  ExpandIcon,
  FileIcon,
  FitIcon,
  RotateIcon,
  ZoomInIcon,
  ZoomOutIcon,
} from './icons';
import { LoadTime, type LoadClock } from './LoadTime';

export function ToolButton({
  label,
  active,
  children,
  className = '',
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { label: string; active?: boolean; children: ReactNode }) {
  return (
    <button
      type="button"
      className={`uv-btn${active ? ' uv-btn-active' : ''} ${className}`}
      aria-label={label}
      title={label}
      aria-pressed={active}
      {...rest}
    >
      {children}
    </button>
  );
}

export function ToolDivider() {
  return <span className="uv-divider" aria-hidden="true" />;
}

function PageInput({
  page,
  pageCount,
  goToPage,
  noun,
}: {
  page: number;
  pageCount: number;
  goToPage: (page: number) => void;
  noun: string;
}) {
  const [draft, setDraft] = useState(String(page));
  useEffect(() => setDraft(String(page)), [page]);
  const commit = () => {
    const value = Number.parseInt(draft, 10);
    if (Number.isFinite(value)) goToPage(Math.min(Math.max(value, 1), pageCount));
    else setDraft(String(page));
  };
  return (
    <div className="uv-group" role="group" aria-label={`${noun} navigation`}>
      <ToolButton label={`Previous ${noun.toLowerCase()}`} disabled={page <= 1} onClick={() => goToPage(page - 1)}>
        <ChevronLeftIcon />
      </ToolButton>
      <span className="uv-page-number">
        <input
          className="uv-page-input"
          value={draft}
          inputMode="numeric"
          aria-label={`Current ${noun.toLowerCase()}`}
          onChange={(e) => setDraft(e.target.value.replace(/[^0-9]/g, ''))}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === 'Enter') commit();
            if (e.key === 'Escape') setDraft(String(page));
          }}
          size={Math.max(String(pageCount).length, 1)}
        />
        <span className="uv-muted">/ {pageCount}</span>
      </span>
      <ToolButton
        label={`Next ${noun.toLowerCase()}`}
        disabled={page >= pageCount}
        onClick={() => goToPage(page + 1)}
      >
        <ChevronRightIcon />
      </ToolButton>
    </div>
  );
}

interface ToolbarProps {
  store: ControlsStore;
  clock: LoadClock;
  fileName: string;
  formatLabel: string;
  /** The file is dragged by its name: puts it into the drag. */
  onDragFile?: (data: DataTransfer) => void;
  onDownload?: () => void;
  onFullscreen: () => void;
  fullscreen: boolean;
}

export function Toolbar({ store, clock, fileName, formatLabel, onDragFile, onDownload, onFullscreen, fullscreen }: ToolbarProps) {
  const c = useControlsState(store);
  const hasZoom = c.zoomIn || c.zoomOut;
  const showPages = c.goToPage && c.pageCount && c.pageCount > 1 && c.page;
  return (
    <div className="uv-toolbar" role="toolbar" aria-label="Viewer toolbar">
      <div
        className="uv-toolbar-file"
        draggable={onDragFile ? true : undefined}
        onDragStart={onDragFile && ((event) => onDragFile(event.dataTransfer))}
      >
        <FileIcon className="uv-file-icon" />
        <span className="uv-file-name" title={fileName}>
          {fileName}
        </span>
        {formatLabel && <span className="uv-badge">{formatLabel}</span>}
        <LoadTime clock={clock} store={store} />
      </div>
      <div className="uv-toolbar-center">
        {showPages ? (
          <PageInput page={c.page!} pageCount={c.pageCount!} goToPage={c.goToPage!} noun={c.pageNoun ?? 'Page'} />
        ) : null}
        {hasZoom ? (
          <div className="uv-group" role="group" aria-label="Zoom">
            <ToolButton label="Zoom out" onClick={c.zoomOut} disabled={!c.zoomOut}>
              <ZoomOutIcon />
            </ToolButton>
            <button
              type="button"
              className="uv-zoom-readout"
              onClick={c.fit}
              title={c.fitLabel ?? 'Fit'}
              aria-label={`Zoom ${Math.round((c.zoom ?? 1) * 100)} percent. ${c.fitLabel ?? 'Fit'}`}
            >
              {formatZoom(c.zoom ?? 1)}
            </button>
            <ToolButton label="Zoom in" onClick={c.zoomIn} disabled={!c.zoomIn}>
              <ZoomInIcon />
            </ToolButton>
          </div>
        ) : null}
        {c.fit && (
          <ToolButton label={c.fitLabel ?? 'Fit'} onClick={c.fit}>
            <FitIcon />
          </ToolButton>
        )}
        {c.rotate && (
          <ToolButton label="Rotate" onClick={c.rotate}>
            <RotateIcon />
          </ToolButton>
        )}
      </div>
      <div className="uv-toolbar-actions">
        {c.tools}
        {c.tools && <ToolDivider />}
        {onDownload && (
          <ToolButton label="Download original file" onClick={onDownload}>
            <DownloadIcon />
          </ToolButton>
        )}
        <ToolButton label={fullscreen ? 'Exit full screen' : 'Full screen'} onClick={onFullscreen}>
          {fullscreen ? <CollapseIcon /> : <ExpandIcon />}
        </ToolButton>
      </div>
    </div>
  );
}

export function formatZoom(zoom: number): string {
  const percent = zoom * 100;
  if (percent >= 10000) return `${(percent / 1000).toFixed(0)}k%`;
  if (percent < 10) return `${percent.toFixed(1)}%`;
  return `${Math.round(percent)}%`;
}
