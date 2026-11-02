import type { StateBoardExplainer } from '../src/lib/explainers';
import { validateExplainer } from '../src/lib/explainers';
import type { MessageSurface } from '../src/lib/surfaces';

/** Synthetic reconstruction of the observed three-lane, eight-step k-means
 * response. It exercises the same grammar without reading the user database. */
export const kmeansBoard: StateBoardExplainer = {
  type: 'state_board',
  title: 'K-means · assignment and centroid updates',
  description: 'Follow six observations through assignment and centroid updates.',
  lanes: [
    {
      id: 'observations',
      label: 'Observations',
      items: Array.from({ length: 6 }, (_, i) => ({
        id: `observation-${i}`,
        label: `Observation ${i + 1}`,
        detail: `x = ${i + 1}, y = ${[2, 1, 5, 4, 8, 9][i]}`,
        role: 'source',
      })),
    },
    {
      id: 'previous',
      label: 'Previous centroid positions',
      items: Array.from({ length: 3 }, (_, i) => ({
        id: `previous-${i}`,
        label: `Previous centroid ${i + 1}`,
        detail: `Cluster ${i + 1} · before update`,
        role: 'muted',
      })),
    },
    {
      id: 'current',
      label: 'Current centroids',
      items: Array.from({ length: 3 }, (_, i) => ({
        id: `current-${i}`,
        label: `Current centroid ${i + 1}`,
        detail: `Cluster ${i + 1} · mean position`,
        role: 'target',
      })),
    },
  ],
  steps: Array.from({ length: 8 }, (_, step) => ({
    title:
      step === 7
        ? 'Assignments have stabilised'
        : `Iteration ${Math.floor(step / 2) + 1} · ${step % 2 ? 'update' : 'assign'}`,
    explanation:
      step % 2
        ? 'Move each centroid to the mean of its assigned observations.'
        : 'Assign each observation to the nearest current centroid.',
    itemOverrides: [
      {
        id: `current-${step % 3}`,
        role: step === 7 ? 'success' : 'active',
        detail: `Cluster ${(step % 3) + 1} · updated mean position`,
      },
      {
        id: 'previous-2',
        hidden: step === 0,
        detail: step % 2 ? 'Centroid before this update' : 'Previous mean for comparison',
      },
    ],
    connections: [
      ...Array.from({ length: 6 }, (_, i) => ({
        fromId: `observation-${i}`,
        toId: `previous-${i === 1 && step > 0 ? 1 : Math.floor(i / 2)}`,
        role: 'source',
      })),
      ...Array.from({ length: 3 }, (_, i) => ({
        fromId: `previous-${i}`,
        toId: `current-${i}`,
        role: 'target',
      })),
    ],
  })),
};
if (!validateExplainer(kmeansBoard)) throw new Error('Invalid k-means layout fixture');

export const visualLayoutFixtures: MessageSurface[] = [
  {
    id: 'kmeans-board',
    messageId: 'kmeans-message',
    kind: 'explainer',
    sequence: 0,
    createdAt: '2026-11-02T12:00:00Z',
    payload: kmeansBoard,
  },
  {
    id: 'tall-diagram',
    messageId: 'tall-diagram-message',
    kind: 'diagram',
    sequence: 0,
    createdAt: '2026-11-02T12:00:00Z',
    payload: {
      type: 'hierarchy',
      title: 'Tall hierarchy · evidence to interpretation',
      nodes: Array.from({ length: 11 }, (_, i) => ({ id: `stage-${i}`, label: `Stage ${i + 1}` })),
      edges: [
        ...Array.from({ length: 6 }, (_, i) => ({ from: `stage-${i}`, to: `stage-${i + 1}` })),
        ...Array.from({ length: 4 }, (_, i) => ({ from: 'stage-6', to: `stage-${i + 7}` })),
      ],
    },
  },
];
