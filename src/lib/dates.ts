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
