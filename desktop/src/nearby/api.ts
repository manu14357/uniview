import { invoke } from '@tauri-apps/api/core';

/**
 * `waiting`: for the other computer, or for the answer of its user.
 * `confirming`: for the user here, who compares the code on both screens. Nothing of the files has gone out yet.
 * `broken`: the connection is gone, and it goes on by itself as soon as there is a new one.
 */
export type TransferState = 'waiting' | 'confirming' | 'running' | 'broken' | 'done' | 'failed' | 'cancelled' | 'refused';

/** Files on their way to another computer, or from it. */
export interface Transfer {
  id: number;
  /** Of the other computer. */
  name: string;
  isSending: boolean;
  state: TransferState;
  /** Six digits that both screens show. Empty until both know them. */
  code: string;
  /** The name is one that is known here, but the key is not the one that belongs to it. */
  isOtherKey: boolean;
  files: number;
  allFiles: number;
  bytes: number;
  allBytes: number;
  /** So many of the files were there before this began, because the same had come in part before. */
  here: number;
  /** Bytes a second. */
  speed: number;
  /** Without the time when there was no connection. */
  ms: number;
  /** Also of one that is done, when something was left out. */
  problem: string;
  /** What was received. */
  made: string[];
}

/** Somebody wants to send something, and waits for an answer. */
export interface Ask {
  id: number;
  name: string;
  code: string;
  /** False while the user there still compares the code. Until then nothing is known of the files, and they cannot be accepted. */
  isReady: boolean;
  files: number;
  bytes: number;
  /** So many of the files are here already, because the same has come in part before. */
  here: number;
  /** The first five of what was chosen there. */
  names: string[];
}

export interface Other {
  id: string;
  name: string;
  isTrusted: boolean;
  /** Its code was compared before, so one click sends. */
  isKnown: boolean;
}

/** A computer that was confirmed. It is known by its key: a name can be chosen by anyone. */
export interface Known {
  key: string;
  name: string;
}

export interface NearbyState {
  isOn: boolean;
  /** Of this computer, as the others see it. */
  name: string;
  /** Where received files go. */
  folder: string;
  /** Their files are taken without asking. */
  trusted: Known[];
  /** Sending to them needs no comparing any more. */
  known: Known[];
  others: Other[];
  asks: Ask[];
  transfers: Transfer[];
  /** Why it is not on, although it was to be. */
  problem: string;
}

/** The event `nearby` brings the whole state whenever something has changed. */
export const nearbyApi = {
  state: () => invoke<NearbyState>('nearby_state'),
  /** An empty name is the name of the computer. */
  set: (isOn: boolean, name: string) => invoke<NearbyState>('nearby_set', { isOn, name }),
  setFolder: (folder: string) => invoke<NearbyState>('nearby_folder', { folder }),
  /** Gives the number of the transfer. */
  send: (to: string, paths: readonly string[]) => invoke<number>('nearby_send', { to, paths }),
  answer: (id: number, isAccepted: boolean, isTrusted: boolean) => invoke<void>('nearby_answer', { id, isAccepted, isTrusted }),
  /** Whether both screens show the same code. If not, nothing is sent. */
  confirm: (id: number, isSame: boolean) => invoke<void>('nearby_confirm', { id, isSame }),
  cancel: (id: number) => invoke<void>('nearby_cancel', { id }),
  /** After a break: does not wait for the next try. */
  tryAgain: (id: number) => invoke<void>('nearby_try_again', { id }),
  /** Forgets a computer altogether: it is asked again before files go there, or come from it. */
  forgetTrusted: (key: string) => invoke<void>('nearby_forget_trusted', { key }),
  forgetTransfer: (id: number) => invoke<void>('nearby_forget_transfer', { id }),
};
