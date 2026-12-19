let format: Intl.DateTimeFormat | undefined;

/** A moment as the reader writes it, with the time zone it is shown in. */
export function formatDate(time: number): string {
  format ??= new Intl.DateTimeFormat(undefined, {
    weekday: 'long',
    year: 'numeric',
    month: 'long',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
    timeZoneName: 'short',
  });
  return format.format(time);
}

/** A day, given as its start in UTC. */
export function formatDay(start: number): string {
  return new Date(start).toLocaleDateString(undefined, { dateStyle: 'full', timeZone: 'UTC' });
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
