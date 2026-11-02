/** Calendar grouping uses the device's local date, independently of UTC storage. */
export function localDateKey(value: string): string {
  const date = new Date(value);
  return `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`;
}
export function startsLocalDate(current: string, previous?: string): boolean {
  return previous === undefined || localDateKey(current) !== localDateKey(previous);
}
export function dateLabel(value: string): string {
  return new Date(value).toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  });
}

/** Catalogue status uses local calendar dates; the exact timestamp stays in its title. */
export function catalogueUpdatedLabel(value: string, now = new Date()): string {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return 'Update time unavailable';
  if (localDateKey(value) === localDateKey(now.toISOString())) return 'Updated today';
  const yesterday = new Date(now);
  yesterday.setDate(yesterday.getDate() - 1);
  if (localDateKey(value) === localDateKey(yesterday.toISOString())) return 'Updated yesterday';
  return `Updated ${date.toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    ...(date.getFullYear() !== now.getFullYear() ? { year: 'numeric' } : {}),
  })}`;
}

/** Compare local calendar days, without treating DST days as 24-hour intervals. */
export function historyDateGroup(value: string, now = new Date()): string {
  const calendarDay = (date: Date) =>
    Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000;
  const days = calendarDay(now) - calendarDay(new Date(value));
  if (days <= 0) return 'Today';
  if (days === 1) return 'Yesterday';
  if (days <= 7) return 'Previous 7 days';
  if (days <= 30) return 'Previous 30 days';
  return 'Older';
}
