import { useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { PaperclipIcon } from '../../ui/icons';
import { LoadingPanel } from '../../ui/Panels';
import { downloadBlob } from '../../utils/download';
import { hasRemoteContent, SafeFrame } from '../text/SafeFrame';
import { parseEml, parseMsg, replaceContentIds, type EmailAttachment, type ParsedEmail } from './parseEmail';

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function toBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

const toBlob = (a: EmailAttachment) => new Blob([a.data as Uint8Array<ArrayBuffer>], { type: a.mime });

export default function EmailRenderer({ data, format, fileName, onReady, onFail }: RendererProps) {
  const [email, setEmail] = useState<ParsedEmail | null>(null);
  const [allowRemote, setAllowRemote] = useState(false);
  const [zoom, setZoom] = useState(1);
  const callbacks = useLatest({ onReady, onFail });

  useEffect(() => {
    let cancelled = false;
    (format === 'msg' ? parseMsg(data.slice(0)) : parseEml(data.slice(0)))
      .then((parsed) => {
        if (cancelled) return;
        setEmail(parsed);
        callbacks.current.onReady({ pageCount: 1, title: parsed.subject || undefined, author: parsed.from || undefined });
      })
      .catch((cause: unknown) => {
        if (cancelled) return;
        callbacks.current.onFail({
          code: 'PARSE_FAILED',
          message: cause instanceof Error ? `This email could not be read: ${cause.message}` : 'This email could not be read.',
          format,
          cause,
        });
      });
    return () => {
      cancelled = true;
    };
  }, [data, format, callbacks]);

  // Inline images referenced from the HTML body by Content-ID. They become
  // data: URLs, because the sandboxed frame cannot read this page's blob: URLs.
  const inline = useMemo(() => {
    const urls = new Map<string, string>();
    for (const attachment of email?.attachments ?? []) {
      if (attachment.contentId && attachment.mime.startsWith('image/') && email?.html?.includes(attachment.contentId)) {
        urls.set(attachment.contentId, `data:${attachment.mime};base64,${toBase64(attachment.data)}`);
      }
    }
    return urls;
  }, [email]);

  const html = useMemo(() => (email?.html ? replaceContentIds(email.html, inline) : null), [email, inline]);
  const remote = useMemo(() => !!html && hasRemoteContent(html), [html]);
  const listed = useMemo(
    () => email?.attachments.filter((a) => !(a.contentId && inline.has(a.contentId))) ?? [],
    [email, inline],
  );

  usePublishControls(
    email && !html
      ? {
          zoom,
          zoomIn: () => setZoom((z) => Math.min(3, z * 1.1)),
          zoomOut: () => setZoom((z) => Math.max(0.6, z / 1.1)),
          fit: () => setZoom(1),
          fitLabel: 'Reset text size',
        }
      : {},
  );

  if (!email) return <LoadingPanel label="Reading email…" />;

  const dateText = email.date?.toLocaleString(undefined, { dateStyle: 'full', timeStyle: 'short' });
  return (
    <div className="uv-email">
      <header className="uv-email-head">
        <h2 className="uv-email-subject">{email.subject || '(no subject)'}</h2>
        <dl className="uv-email-meta">
          {email.from && (
            <>
              <dt>From</dt>
              <dd>{email.from}</dd>
            </>
          )}
          {email.to.length > 0 && (
            <>
              <dt>To</dt>
              <dd>{email.to.join(', ')}</dd>
            </>
          )}
          {email.cc.length > 0 && (
            <>
              <dt>Cc</dt>
              <dd>{email.cc.join(', ')}</dd>
            </>
          )}
          {dateText && (
            <>
              <dt>Date</dt>
              <dd>{dateText}</dd>
            </>
          )}
        </dl>
        {listed.length > 0 && (
          <ul className="uv-attachments" aria-label="Attachments">
            {listed.map((attachment, i) => (
              <li key={`${i}:${attachment.name}`}>
                <button
                  type="button"
                  className="uv-attachment"
                  title={`Download ${attachment.name}`}
                  onClick={() => downloadBlob(toBlob(attachment), attachment.name)}
                >
                  <PaperclipIcon />
                  <span className="uv-attachment-name">{attachment.name}</span>
                  <span className="uv-muted">{formatSize(attachment.data.byteLength)}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </header>
      {html && remote && !allowRemote && (
        <div className="uv-notice">
          <span>Remote images are blocked to protect your privacy.</span>
          <button type="button" className="uv-link" onClick={() => setAllowRemote(true)}>
            Load images
          </button>
        </div>
      )}
      <div className="uv-email-body">
        {html ? (
          <SafeFrame html={html} title={`Message: ${email.subject || fileName}`} allowRemote={allowRemote} />
        ) : (
          <pre className="uv-email-text" style={{ fontSize: `${14 * zoom}px` }}>
            {email.text || '(This message has no text.)'}
          </pre>
        )}
      </div>
    </div>
  );
}
