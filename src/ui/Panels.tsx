import { Component, type ErrorInfo, type ReactNode } from 'react';
import type { ViewerError } from '../core/types';
import { AlertIcon, DownloadIcon, FileIcon, FlagIcon, RetryIcon } from './icons';
import { explain, formatSize, reportUrl, type ProblemFile } from './problem';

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

interface ErrorPanelProps {
  error: ViewerError;
  file?: ProblemFile;
  onRetry?: () => void;
  onDownload?: () => void;
  /** Offer to report it to UniView. */
  canReport?: boolean;
}

/** What went wrong, in plain words, and what can be done about it. */
export function ErrorPanel({ error, file, onRetry, onDownload, canReport }: ErrorPanelProps) {
  const { tone, title, text, advice, detail, canRetry } = explain(error);
  const retry = canRetry ? onRetry : undefined;
  return (
    <div className="uv-panel uv-problem-panel">
      <div className="uv-problem" role="alert" data-tone={tone}>
        <div className="uv-problem-icon">{tone === 'fault' ? <AlertIcon size={24} /> : <FileIcon size={24} />}</div>
        <div className="uv-problem-title">{title}</div>
        <p className="uv-problem-text">{text}</p>
        {advice && <p className="uv-problem-text">{advice}</p>}
        {file?.name && (
          <div className="uv-problem-file" title={file.name}>
            <FileIcon size={14} />
            <span className="uv-problem-name">{file.name}</span>
            {!!file.size && <span className="uv-problem-size">{formatSize(file.size)}</span>}
          </div>
        )}
        {(retry || onDownload) && (
          <div className="uv-problem-actions">
            {retry && (
              <button type="button" className="uv-button" onClick={retry}>
                <RetryIcon /> Try again
              </button>
            )}
            {onDownload && (
              <button type="button" className={retry ? 'uv-button uv-button-quiet' : 'uv-button'} onClick={onDownload}>
                <DownloadIcon /> Download file
              </button>
            )}
          </div>
        )}
        {detail && (
          <details className="uv-problem-detail">
            <summary>Technical details</summary>
            <code>{detail}</code>
          </details>
        )}
        {canReport && (
          <a
            className="uv-problem-report"
            href={reportUrl(error, file)}
            target="_blank"
            rel="noopener noreferrer"
            title="Opens a new issue on GitHub. The name and content of the file are not sent."
          >
            <FlagIcon size={14} /> Report this problem
          </a>
        )}
      </div>
    </div>
  );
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
