/** When days, weeks, months and years begin here, in milliseconds since 1970. Weeks begin on Monday. */
export function daysAround(now: number) {
  const date = new Date(now);
  const [year, month, day] = [date.getFullYear(), date.getMonth(), date.getDate()];
  const at = (...when: [year: number, month: number, day: number]) => new Date(...when).getTime();
  const monday = day - ((date.getDay() + 6) % 7);
  return {
    today: at(year, month, day),
    yesterday: at(year, month, day - 1),
    week: at(year, month, monday),
    lastWeek: at(year, month, monday - 7),
    month: at(year, month, 1),
    lastMonth: at(year, month - 1, 1),
    year: at(year, 0, 1),
  };
}

const two = (value: number) => String(value).padStart(2, '0');

/** `2026-12-31`, on the calendar here. */
export function isoDay(time: number): string {
  const date = new Date(time);
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
}

/** `14:05` */
export function isoTime(time: number): string {
  const date = new Date(time);
  return `${two(date.getHours())}:${two(date.getMinutes())}`;
}
