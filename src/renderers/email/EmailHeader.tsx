import { Fragment, useState, type ReactNode } from 'react';
import { formatFromMime, formatFromName } from '../../core/formats';
import { DownloadIcon, PaperclipIcon } from '../../ui/icons';
import { formatDate, formatDay, formatSize } from './formatDate';
import type { EmailAddress, EmailAttachment, EmailMessage } from './protocol';

/** People named before the rest is folded away. */
const MOST_PEOPLE = 12;

function Person({ name, address }: EmailAddress) {
  if (!name || !address) return <span className="uv-email-person">{name || address}</span>;
  return (
    <span className="uv-email-person">
      {name} <span className="uv-muted">&lt;{address}&gt;</span>
    </span>
  );
}

function People({ list }: { list: EmailAddress[] }) {
  const [all, setAll] = useState(false);
  const shown = all || list.length <= MOST_PEOPLE + 1 ? list : list.slice(0, MOST_PEOPLE);
  return (
    <>
      {shown.map((person, i) => (
        <Fragment key={i}>
          {i > 0 && ', '}
          <Person {...person} />
        </Fragment>
      ))}
      {shown.length < list.length && (
        <>
          {' '}
          <button type="button" className="uv-link" onClick={() => setAll(true)}>
            and {(list.length - shown.length).toLocaleString()} more
          </button>
        </>
      )}
    </>
  );
}

/** Whether the viewer can show this attachment itself. */
const canOpen = ({ name, mime }: EmailAttachment) =>
  !!(formatFromName(name) ?? (name.includes('.') ? null : formatFromMime(mime)));

interface AttachmentsProps {
  list: EmailAttachment[];
  onOpen: (index: number) => void;
  onDownload: (index: number) => void;
}

function Attachments({ list, onOpen, onDownload }: AttachmentsProps) {
  const items = list.flatMap((attachment, index) => (attachment.shown ? [] : [{ attachment, index }]));
  if (!items.length) return null;
  return (
    <ul className="uv-attachments" aria-label="Attachments">
      {items.map(({ attachment, index }) => {
        const opens = canOpen(attachment);
        return (
          <li key={index} className="uv-attachment">
            <button
              type="button"
              className="uv-attachment-main"
              title={`${opens ? 'Open' : 'Download'} ${attachment.name}`}
              onClick={() => (opens ? onOpen : onDownload)(index)}
            >
              <PaperclipIcon />
              <span className="uv-attachment-name">{attachment.name}</span>
              <span className="uv-muted">{formatSize(attachment.size)}</span>
            </button>
            {opens && (
              <button
                type="button"
                className="uv-attachment-download"
                aria-label={`Download ${attachment.name}`}
                title={`Download ${attachment.name}`}
                onClick={() => onDownload(index)}
              >
                <DownloadIcon />
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** Subject, people, date and attachments above a message. */
export function EmailHeader({ message, ...actions }: { message: EmailMessage } & Omit<AttachmentsProps, 'list'>) {
  const rows: [string, ReactNode][] = [];
  const people = (label: string, list: EmailAddress[]) => {
    if (list.length) rows.push([label, <People key={label} list={list} />]);
  };
  people('From', message.from);
  people('To', message.to);
  people('Cc', message.cc);
  people('Bcc', message.bcc);
  const sender = message.from[0]?.address.toLowerCase();
  if (message.replyTo.some(({ address }) => address && address.toLowerCase() !== sender)) people('Reply to', message.replyTo);
  if (message.date !== undefined) rows.push(['Date', formatDate(message.date)]);
  for (const { label, text, time, day } of message.details) {
    rows.push([label, text ?? (day !== undefined ? formatDay(day) : formatDate(time!))]);
  }
  return (
    <header className="uv-email-head">
      <h2 className="uv-email-subject">{message.subject || '(no subject)'}</h2>
      <dl className="uv-email-meta">
        {rows.map(([label, value], i) => (
          <Fragment key={i}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </Fragment>
        ))}
      </dl>
      <Attachments list={message.attachments} {...actions} />
    </header>
  );
}
