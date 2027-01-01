/** Each window begins somewhere else, so that two of them never ask the app under the same number. */
let last = Math.floor(Math.random() * 2 ** 30) * 2 ** 20;

/** A number for some work that the app does, to follow it and to end it. */
export const nextNumber = (): number => ++last;
