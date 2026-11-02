import array from './fixtures/rust-array-explainer.json';
import ownership from './fixtures/ownership-explainer.json';
import comparison from './fixtures/comparison-explainer.json';
import {
  validateExplainer,
  type SequenceExplainer,
  type StateBoardExplainer,
  type ComparisonExplainer,
} from '../src/lib/explainers';
import type { MessageSurface } from '../src/lib/surfaces';
// The same JSON examples exercise the production Rust parser and tool registry.
for (const spec of [array, ownership, comparison]) {
  if (!validateExplainer(spec)) throw new Error(`Invalid canonical explainer: ${spec.title}`);
}
export const rustArray = array as SequenceExplainer;
export const ownershipMove = ownership as StateBoardExplainer;
export const textComparison = comparison as ComparisonExplainer;
export const explainerFixtures: MessageSurface[] = [rustArray, ownershipMove, textComparison].map(
  (payload, i) => ({
    id: `explainer-${i}`,
    messageId: `explainer-message-${i}`,
    createdAt: '2026-11-02T12:00:00Z',
    kind: 'explainer',
    sequence: 0,
    payload,
  }),
);
