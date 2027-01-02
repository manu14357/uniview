export interface Built {
  /** The pages that were written, such as `docs/props.html`. */
  pages: string[];
  /** Pictures that are not there yet, only with `allowMissing`. */
  warnings: string[];
}
/** Writes the website into `out`. Throws when it has a mistake, with all of them in the message. */
export function buildSite(options: { root: string; out?: string; allowMissing?: boolean }): Built;
