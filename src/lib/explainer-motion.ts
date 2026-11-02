/** Read the CSS vocabulary once per surface; JavaScript only retains outgoing
 * snapshots and schedules playback. The browser performs all interpolation. */
export function explainerTiming(element: HTMLElement) {
  const style = getComputedStyle(element);
  const root = getComputedStyle(document.documentElement);
  const milliseconds = (name: string) => {
    const value = (style.getPropertyValue(name) || root.getPropertyValue(name)).trim();
    return (parseFloat(value) || 0) * (value.endsWith('ms') ? 1 : 1000);
  };
  return {
    settle: Math.max(milliseconds('--motion-state'), milliseconds('--motion-emphasis')),
    rest: milliseconds('--motion-rest'),
  };
}
import { effectiveItem, type ItemOverride, type VisualItem } from './explainers';

/** Deduplicated inspection copies reserve the tallest possible readout with
 * CSS grid, including long details. They are invisible and aria-hidden; only
 * the selected item is exposed. No measurements or per-item observers run. */
export function inspectionStates<T extends VisualItem>(
  items: T[],
  steps: { itemOverrides: ItemOverride[] }[],
) {
  const states = [[], ...steps.map((step) => step.itemOverrides)].flatMap((overrides) =>
    items.map((item) => effectiveItem(item, overrides)),
  );
  return [...new Map(states.map((item) => [JSON.stringify(item), item])).values()];
}
