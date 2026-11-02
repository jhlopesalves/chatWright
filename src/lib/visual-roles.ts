/** A closed semantic vocabulary; never interpolate model-supplied style code. */
export const visualRoles = [
  'neutral',
  'active',
  'selected',
  'range',
  'source',
  'target',
  'success',
  'warning',
  'muted',
] as const;
export type VisualRole = (typeof visualRoles)[number];
export function isVisualRole(value: unknown): value is VisualRole | null | undefined {
  return value == null || (typeof value === 'string' && visualRoles.some((role) => role === value));
}
