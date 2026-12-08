import { Component, type ErrorInfo, type ReactNode } from 'react';
import type { ViewerError } from '../core/types';
import { AlertIcon, DownloadIcon } from './icons';

export function LoadingPanel({ label, progress, detail }: { label: string; progress?: number; detail?: string }) {
  const percent = progress !== undefined ? Math.round(progress * 100) : undefined;
  return (
    <div className="uv-panel" role="status" aria-live="polite">
      <div className="uv-spinner" aria-hidden="true" />
      <div className="uv-panel-title">{label}</div>
      {detail && <div className="uv-panel-detail">{detail}</div>}
      {percent !== undefined && (
        <div
          className="uv-progress"
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
        >
          <div className="uv-progress-bar" style={{ width: `${percent}%` }} />
        </div>
      )}
    </div>
  );
}

export function ErrorPanel({ error, onDownload }: { error: ViewerError; onDownload?: () => void }) {
  return (
    <div className="uv-panel" role="alert">
      <AlertIcon size={32} className="uv-panel-icon-error" />
      <div className="uv-panel-title">{errorTitle(error)}</div>
      <div className="uv-panel-detail">{error.message}</div>
      {onDownload && (
        <button type="button" className="uv-button" onClick={onDownload}>
          <DownloadIcon /> Download file
        </button>
      )}
    </div>
  );
}

function errorTitle(error: ViewerError): string {
  switch (error.code) {
    case 'FETCH_FAILED':
      return 'Could not load the file';
    case 'UNKNOWN_FORMAT':
      return 'Unknown file type';
    case 'UNSUPPORTED_FORMAT':
      return 'Preview not available';
    case 'WEBGL_UNAVAILABLE':
      return 'Graphics not available';
    default:
      return 'This file could not be displayed';
  }
}

interface BoundaryProps {
  onError: (error: ViewerError) => void;
  children: ReactNode;
  fallback: (error: ViewerError) => ReactNode;
}

/** Turns a renderer crash into the standard error panel. */
export class RendererBoundary extends Component<BoundaryProps, { error: ViewerError | null }> {
  state = { error: null as ViewerError | null };

  static getDerivedStateFromError(cause: unknown) {
    return {
      error: {
        code: 'RENDER_FAILED' as const,
        message: cause instanceof Error ? cause.message : 'The viewer stopped unexpectedly.',
        cause,
      },
    };
  }

  componentDidCatch(_cause: unknown, _info: ErrorInfo) {
    if (this.state.error) this.props.onError(this.state.error);
  }

  render() {
    return this.state.error ? this.props.fallback(this.state.error) : this.props.children;
  }
}
