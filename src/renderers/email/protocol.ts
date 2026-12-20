export interface EmailAddress {
  /** Empty when only the address is known. */
  name: string;
  /** Empty when only the name is known, as with Outlook's internal addresses. */
  address: string;
}

export interface EmailAttachment {
  name: string;
  mime: string;
  size: number;
  /** A picture that the message shows in its text. */
  shown: boolean;
}

/** A fact beyond the usual ones, such as the place of a meeting. */
export interface EmailDetail {
  label: string;
  text?: string;
  /** Milliseconds since 1970. */
  time?: number;
  /** A day without a time: milliseconds from 1970 to its start in UTC. */
  day?: number;
}

export interface EmailMessage {
  subject: string;
  from: EmailAddress[];
  to: EmailAddress[];
  cc: EmailAddress[];
  bcc: EmailAddress[];
  replyTo: EmailAddress[];
  /** Milliseconds since 1970. */
  date?: number;
  attachments: EmailAttachment[];
  details: EmailDetail[];
  /** What the reader should know, such as that the message is encrypted. */
  notes: string[];
  /** Untrusted, with the pictures of the message already in it. */
  html?: string;
  text?: string;
}

/** What the email worker answers. The page numbers the files it opens. */
export type EmailApi = {
  /** Opens a file; gives how many messages it has and the first of them. */
  open: (file: number, data: ArrayBuffer) => { count: number; message: EmailMessage };
  message: (file: number, number: number) => EmailMessage;
  attachment: (file: number, number: number, index: number) => Uint8Array<ArrayBuffer>;
  close: (file: number) => void;
  /** Turns a document in RTF into HTML. Untrusted, with its pictures in it. */
  richText: (data: ArrayBuffer) => string;
};
