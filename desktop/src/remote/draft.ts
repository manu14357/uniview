import { readAddress } from './address';
import type { Server, Tested } from './api';

/** What stands in the fields of the dialog for a server. */
export interface Draft {
  name: string;
  host: string;
  port: string;
  user: string;
  /** `null` while it is the one that is kept, which the page does not know. */
  password: string | null;
  isKept: boolean;
  isEncrypted: boolean;
  /** The user knows what it means that it is not encrypted. */
  isAware: boolean;
  fingerprint: string | null;
  start: string;
}

const EMPTY: Draft = {
  name: '',
  host: '',
  port: '21',
  user: '',
  password: '',
  isKept: true,
  isEncrypted: true,
  isAware: false,
  fingerprint: null,
  start: '',
};

/** For a new server, with what is known of it already from a typed address. */
export const draftOf = (typed = ''): Draft => withAddress(EMPTY, typed);

export const draftOfServer = ({
  name,
  host,
  port,
  user,
  isEncrypted,
  fingerprint,
  start,
  asks,
}: Server): Draft => ({
  name,
  host,
  port: String(port),
  user,
  password: user ? null : '',
  isKept: !asks,
  isEncrypted,
  isAware: !isEncrypted,
  fingerprint,
  start,
});

/** The field for the address takes a whole one, too: its pieces go where they belong. */
export function withAddress(draft: Draft, text: string): Draft {
  const typed = readAddress(text);
  if (!typed) return { ...draft, host: text, fingerprint: null };
  const { host, port, user, password, folder } = typed;
  return {
    ...draft,
    host,
    port: String(port),
    fingerprint: null,
    ...(user && { user, password }),
    ...(folder && { start: folder }),
  };
}

/** What is wrong with the fields, or an empty text. */
export function problemOf({ host, port, isEncrypted, isAware }: Draft): string {
  const name = host.trim();
  if (!name) return 'Type the address of the server, such as ftp.example.com.';
  if (/^sftp:/i.test(name))
    return 'SFTP servers cannot be opened yet. Many of them also speak FTP with encryption.';
  if (/^[a-z]+:\/\//i.test(name) || /[\s/\\@?#%"<>]/.test(name))
    return 'This is not the address of a server. It looks like ftp.example.com or 192.168.1.20.';
  if (!/^\d+$/.test(port.trim()) || Number(port) < 1 || Number(port) > 65535)
    return 'The port is a number from 1 to 65535. Most servers have 21.';
  if (!isEncrypted && !isAware) return 'Say that you know what it means to go without encryption.';
  return '';
}

/** As it is kept, once the fields are good. */
export const serverOf = ({
  name,
  host,
  port,
  user,
  isKept,
  isEncrypted,
  fingerprint,
  start,
}: Draft): Server => ({
  name: name.trim(),
  host: host.trim(),
  port: Number(port),
  user: user.trim(),
  isEncrypted,
  fingerprint: isEncrypted ? fingerprint : null,
  start: start.trim(),
  asks: !isKept,
});

export const wordsOf = (tested: Tested): string => {
  if (tested.kind === 'good') return 'The connection works.';
  return tested.kind === 'plain' ? 'This server does not offer encryption.' : tested.text;
};

/** A fingerprint in two lines, so that people can compare it piece by piece. */
export function inLines(fingerprint: string): string[] {
  const pieces = fingerprint.split(':');
  return [pieces.slice(0, 16), pieces.slice(16)]
    .filter((line) => line.length)
    .map((line) => line.join(':'));
}
