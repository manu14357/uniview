import { invoke } from '@tauri-apps/api/core';

/** A server that the user knows, as src-tauri/src/remote/store.rs keeps it. Its password never comes to the page. */
export interface Server {
  name: string;
  host: string;
  port: number;
  /** Empty for everybody. */
  user: string;
  isEncrypted: boolean;
  /** Of a certificate that nobody vouches for, and that the user said yes to. */
  fingerprint: string | null;
  /** The folder to begin with. */
  start: string;
  /** The password is asked for each time the app was started. */
  asks: boolean;
}

export interface KnownServer extends Server {
  /** The path of all that is there, and of the folder that it begins with. */
  address: string;
  path: string;
}

/** What came of a first connection. */
export type Tested =
  | { kind: 'good'; start: string }
  | { kind: 'password' | 'plain' | 'failed'; text: string }
  | { kind: 'certificate'; text: string; fingerprint: string };

/** The event `remote-asks`: a server cannot be opened before the user says something. */
export interface Asks {
  address: string;
  kind: 'password' | 'certificate' | 'plain';
  text: string;
  fingerprint: string | null;
}

export interface Phone {
  name: string;
  path: string;
  total: number;
  free: number;
}

export const remoteApi = {
  /** The event `remote-servers` tells when there are others. */
  servers: () => invoke<KnownServer[]>('remote_servers'),
  /** `old` is the address of the one that it takes the place of. Without a password the one from before stays. */
  save: (server: Server, password: string | null, old: string | null) =>
    invoke<{ server: KnownServer; note: string | null }>('remote_save', { server, password, old }),
  remove: (address: string) => invoke<void>('remote_remove', { address }),
  /** Logs in once, and keeps nothing. */
  test: (server: Server, password: string | null, old: string | null) =>
    invoke<Tested>('remote_test', { server, password, old }),
  /** What the user said when a server asked. Gives what is not as it should be. */
  answer: (
    address: string,
    answer: { password?: string; isKept?: boolean; fingerprint?: string },
  ) =>
    invoke<string | null>('remote_answer', {
      address,
      password: answer.password ?? null,
      isKept: answer.isKept ?? false,
      fingerprint: answer.fingerprint ?? null,
    }),
  /** Phones and cameras that are connected now. */
  phones: () => invoke<Phone[]>('remote_phones'),
};
