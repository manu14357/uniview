import { useCallback, useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { UniView } from '../../core/UniView';
import { ChevronLeftIcon } from '../../ui/icons';
import { LoadingPanel } from '../../ui/Panels';
import { downloadBlob } from '../../utils/download';
import { EngineError } from '../shared/engineHost';
import { hasRemoteContent, SafeFrame } from '../text/SafeFrame';
import type { EmailFile } from './emailClient';
import { EmailHeader } from './EmailHeader';
import { readPlainText, type TextPiece } from './plainText';
import { takeEmailRead } from './preload';
import type { EmailMessage } from './protocol';

function Pieces({ pieces }: { pieces: TextPiece[] }) {
  return pieces.map((piece, i) => {
    if (piece.kind === 'text') return piece.text;
    if (piece.kind === 'link') {
      return (
        <a key={i} href={piece.href} target="_blank" rel="noopener noreferrer">
          {piece.text}
        </a>
      );
    }
    return (
      <span key={i} className="uv-email-quote">
        <Pieces pieces={piece.pieces} />
      </span>
    );
  });
}

function MessageBody({ message, title, zoom }: { message: EmailMessage; title: string; zoom: number }) {
  const [allowRemote, setAllowRemote] = useState(false);
  const { html, text } = message;
  const remote = useMemo(() => !!html && hasRemoteContent(html), [html]);
  const pieces = useMemo(() => (html ? [] : readPlainText(text ?? '')), [html, text]);
  return (
    <>
      {remote && !allowRemote && (
        <div className="uv-notice">
          <span>Remote images are blocked to protect your privacy.</span>
          <button type="button" className="uv-link" onClick={() => setAllowRemote(true)}>
            Load images
          </button>
        </div>
      )}
      <div className="uv-email-body">
        {html ? (
          <SafeFrame html={html} title={title} allowRemote={allowRemote} />
        ) : (
          <pre className="uv-email-text" tabIndex={0} style={{ fontSize: `${14 * zoom}px` }}>
            {pieces.length ? <Pieces pieces={pieces} /> : '(This message has no text.)'}
          </pre>
        )}
      </div>
    </>
  );
}

/** Text of an error for the reader; the engine's are written for them. */
const explain = (cause: unknown) => (cause instanceof Error ? cause.message : 'This email could not be read.');

export default function EmailRenderer({ data, format, fileName, theme, initialPage, onReady, onFail }: RendererProps) {
  const [file, setFile] = useState<EmailFile | null>(null);
  const [page, setPage] = useState(1);
  const [message, setMessage] = useState<EmailMessage | null>(null);
  const [attachment, setAttachment] = useState<{ name: string; blob: Blob } | null>(null);
  const [problem, setProblem] = useState('');
  const [zoom, setZoom] = useState(1);
  const callbacks = useLatest({ onReady, onFail });
  const firstPage = useLatest(initialPage);

  useEffect(() => {
    let closed = false;
    const opening = takeEmailRead(data);
    opening.file.then(
      (result) => {
        if (closed) return;
        const { first, count } = result;
        setFile(result);
        setPage(Math.min(count, Math.max(1, firstPage.current)));
        const sender = first.from[0];
        callbacks.current.onReady({
          pageCount: count,
          title: first.subject || undefined,
          author: sender ? (sender.name && sender.address ? `${sender.name} <${sender.address}>` : sender.name || sender.address) : undefined,
        });
      },
      (cause: unknown) => {
        if (closed) return;
        const unsupported = cause instanceof EngineError && cause.code === 'unsupported';
        callbacks.current.onFail({
          code: unsupported ? 'UNSUPPORTED_FORMAT' : 'PARSE_FAILED',
          message: explain(cause),
          format,
          cause,
        });
      },
    );
    return () => {
      closed = true;
      opening.drop();
    };
  }, [data, format, callbacks, firstPage]);

  useEffect(() => {
    if (!file) return;
    let left = false;
    setAttachment(null);
    setProblem('');
    if (page === 1) setMessage(file.first);
    else {
      file.message(page - 1).then(
        (next) => !left && setMessage(next),
        (cause: unknown) => !left && setProblem(explain(cause)),
      );
    }
    return () => {
      left = true;
    };
  }, [file, page]);

  const shown = useLatest(message);
  const withAttachment = useCallback(
    (index: number, use: (blob: Blob, name: string) => void) => {
      const found = message?.attachments[index];
      if (!file || !found) return;
      setProblem('');
      // The reader may be at another message by the time it is there.
      file.attachment(page - 1, index).then(
        (bytes) => shown.current === message && use(new Blob([bytes], { type: found.mime }), found.name),
        (cause: unknown) => shown.current === message && setProblem(explain(cause)),
      );
    },
    [file, message, page, shown],
  );

  const count = file?.count ?? 1;
  usePublishControls({
    ...(count > 1 && {
      page,
      pageCount: count,
      goToPage: (n: number) => setPage(Math.min(count, Math.max(1, Math.round(n)))),
      pageNoun: 'Message',
    }),
    ...(message &&
      !message.html &&
      !attachment && {
        zoom,
        zoomIn: () => setZoom((z) => Math.min(3, z * 1.1)),
        zoomOut: () => setZoom((z) => Math.max(0.6, z / 1.1)),
        fit: () => setZoom(1),
        fitLabel: 'Reset text size',
      }),
  });

  if (!message) return <LoadingPanel label="Reading email…" />;
  if (attachment) {
    return (
      <div className="uv-email">
        <div className="uv-email-back">
          <button type="button" className="uv-link" onClick={() => setAttachment(null)}>
            <ChevronLeftIcon /> Back to the message
          </button>
        </div>
        <UniView file={attachment.blob} fileName={attachment.name} theme={theme} className="uv-email-opened" />
      </div>
    );
  }
  return (
    <div className="uv-email">
      <EmailHeader
        message={message}
        onOpen={(index) => withAttachment(index, (blob, name) => setAttachment({ blob, name }))}
        onDownload={(index) => withAttachment(index, downloadBlob)}
      />
      {[...message.notes, problem].filter(Boolean).map((note) => (
        <div key={note} className="uv-notice" role="status">
          <span>{note}</span>
        </div>
      ))}
      <MessageBody key={page} message={message} title={`Message: ${message.subject || fileName}`} zoom={zoom} />
    </div>
  );
}
