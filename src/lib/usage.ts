import type { UsageSummary } from './types';

export type UsageScope = 'conversation' | 'day' | 'month';

/** Local calendar constructors honour the offset at the boundary, including DST. */
export function localUsagePeriod(scope: 'day' | 'month', now = new Date()) {
  const start = new Date(now.getFullYear(), now.getMonth(), scope === 'day' ? now.getDate() : 1);
  return { since: start.toISOString(), until: now.toISOString() };
}

/** Keep small charges legible without giving monthly totals spurious precision. */
export function formatUsd(value: number): string {
  if (value === 0) return '$0.00';
  const digits = value >= 1 ? 2 : value >= 0.01 ? 4 : value >= 0.0001 ? 5 : 7;
  if (value > 0 && value < 0.0000001) return '<$0.0000001';
  return `$${value.toFixed(digits)}`;
}

/** Label persisted aggregate provenance without marking reported portions as estimates. */
export function formatAggregateCost(
  cost: Pick<UsageSummary, 'costUsd' | 'reportedCostUsd' | 'estimatedCostUsd'>,
): string {
  const amount = formatUsd(cost.costUsd);
  if (cost.costUsd === 0) return amount;
  if (cost.reportedCostUsd > 0 && cost.estimatedCostUsd > 0) return `${amount} accounted`;
  return cost.estimatedCostUsd > 0 ? `~${amount} estimated` : `${amount} reported`;
}
