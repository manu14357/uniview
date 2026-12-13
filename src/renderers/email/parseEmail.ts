import type { Address } from 'postal-mime';

export interface EmailAttachment {
  name: string;
  mime: string;
  data: Uint8Array;
  contentId?: string;
}

export interface ParsedEmail {
  subject: string;
  from: string;
  to: string[];
  cc: string[];
  date?: Date;
  html?: string;
  text?: string;
  attachments: EmailAttachment[];
}

function formatAddress(address: Address): string {
  if (address.group) {
    return `${address.name}: ${address.group.map(formatAddress).join(', ')}`;
  }
  return address.name && address.name !== address.address
    ? `${address.name} <${address.address}>`
    : address.address || address.name;
}

function toBytes(content: ArrayBuffer | Uint8Array | string): Uint8Array {
  if (typeof content === 'string') return new TextEncoder().encode(content);
  return content instanceof Uint8Array ? content : new Uint8Array(content);
}

function parseDate(value: string | undefined): Date | undefined {
  if (!value) return undefined;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? undefined : date;
}

const stripBrackets = (id: string | undefined) => id?.trim().replace(/^<|>$/g, '') || undefined;

/** Read an RFC 822 (.eml) message. */
export async function parseEml(data: ArrayBuffer): Promise<ParsedEmail> {
  const { default: PostalMime } = await import('postal-mime');
  const email = await PostalMime.parse(data, { attachmentEncoding: 'arraybuffer' });
  return {
    subject: email.subject ?? '',
    from: email.from ? formatAddress(email.from) : '',
    to: (email.to ?? []).map(formatAddress),
    cc: (email.cc ?? []).map(formatAddress),
    date: parseDate(email.date),
    html: email.html,
    text: email.text,
    attachments: email.attachments.map((a, i) => ({
      name: a.filename || `attachment-${i + 1}`,
      mime: a.mimeType || 'application/octet-stream',
      data: toBytes(a.content),
      contentId: stripBrackets(a.contentId),
    })),
  };
}

/** Read an Outlook (.msg) message. */
export async function parseMsg(data: ArrayBuffer): Promise<ParsedEmail> {
  const { default: MsgReader } = await import('@kenjiuno/msgreader');
  const reader = new MsgReader(data);
  const info = reader.getFileData();
  if ((info as { error?: string }).error) throw new Error((info as { error?: string }).error);
  const person = (name?: string, email?: string) =>
    name && email && name !== email ? `${name} <${email}>` : (email ?? name ?? '');
  const recipients = info.recipients ?? [];
  const pick = (type: 'to' | 'cc') =>
    recipients
      .filter((r) => (r.recipType ?? 'to') === type)
      .map((r) => person(r.name, r.smtpAddress ?? smtpOnly(r.email)));
  const attachments: EmailAttachment[] = [];
  for (const attachment of info.attachments ?? []) {
    try {
      const file = reader.getAttachment(attachment);
      attachments.push({
        name: file.fileName || attachment.fileName || `attachment-${attachments.length + 1}`,
        mime: attachment.attachMimeTag || 'application/octet-stream',
        data: file.content,
        contentId: stripBrackets(attachment.pidContentId),
      });
    } catch {
      // An unreadable attachment should not hide the message.
    }
  }
  const html = info.bodyHtml ?? (info.html ? new TextDecoder('utf-8').decode(info.html) : undefined);
  return {
    subject: info.subject ?? '',
    from: person(
      info.senderName,
      info.senderSmtpAddress ??
        info.sentRepresentingSmtpAddress ??
        info.creatorSMTPAddress ??
        smtpOnly(info.senderEmail),
    ),
    to: pick('to'),
    cc: pick('cc'),
    date: parseDate(info.messageDeliveryTime ?? info.clientSubmitTime),
    html,
    text: info.body,
    attachments,
  };
}

/** An address unless it is an Exchange directory name such as /O=EXCHANGELABS/... */
function smtpOnly(address?: string): string | undefined {
  return address && !address.startsWith('/') ? address : undefined;
}

/** Swap cid: references for the URLs of the matching inline attachments. */
export function replaceContentIds(html: string, urls: Map<string, string>): string {
  if (!urls.size) return html;
  return html.replace(/cid:([^"'\s)>]+)/gi, (match, id: string) => {
    let key = id;
    try {
      key = decodeURIComponent(id);
    } catch {
      // keep the raw id
    }
    return urls.get(key) ?? match;
  });
}
