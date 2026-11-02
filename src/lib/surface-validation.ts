/** Shared bounded primitives for persisted semantic surfaces. */
export type RecordValue = Record<string, unknown>;
export function record(value: unknown): value is RecordValue {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}
export function fields(value: unknown, allowed: string[]): value is RecordValue {
  return record(value) && Object.keys(value).every((key) => allowed.includes(key));
}
export const text = (v: unknown, max: number): v is string =>
  typeof v === 'string' && !!v.trim() && [...v].length <= max;
export const optional = (v: unknown, max: number) => v == null || text(v, max);
export const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
export const identifier = (v: unknown): v is string => text(v, 80) && /^[a-zA-Z0-9_-]+$/.test(v);
export const list = (v: unknown, min: number, max: number): v is unknown[] =>
  Array.isArray(v) && v.length >= min && v.length <= max;
