import type { ChartSpec, DiagramSpec, LearningActivity, MessageSurface } from '../src/lib/surfaces';
const chart = (type: 'bar' | 'line' | 'scatter' | 'pie'): ChartSpec => ({
  type,
  title: `${type[0].toUpperCase() + type.slice(1)} · observed values`,
  description: 'Synthetic observations; values are shown without aggregation.',
  xLabel: type === 'scatter' ? 'Input' : 'Condition',
  series: [
    { label: 'Observed', valueFormat: 'raw' },
    ...(type === 'pie' ? [] : [{ label: 'Comparison', valueFormat: 'raw' as const }]),
  ],
  data: [
    { x: type === 'scatter' ? 1 : 'A', values: type === 'pie' ? [18] : [18, 12] },
    { x: type === 'scatter' ? 2 : 'B', values: type === 'pie' ? [27] : [27, 22] },
    { x: type === 'scatter' ? 3 : 'C', values: type === 'pie' ? [21] : [21, 28] },
  ],
});
const graph = (type: 'flow' | 'hierarchy'): DiagramSpec => ({
  type,
  title: type === 'flow' ? 'Flow · evidence review' : 'Hierarchy · analytical decisions',
  description: 'Relationships are supplied as semantic nodes and edges.',
  nodes: [
    { id: 'source', label: 'Source evidence' },
    { id: 'validate', label: 'Validate assumptions' },
    { id: 'interpret', label: 'Interpret the result' },
  ],
  edges: [
    { from: 'source', to: 'validate', label: 'inspect' },
    { from: 'validate', to: 'interpret', label: 'explain' },
    ...(type === 'flow' ? [{ from: 'interpret', to: 'source', label: 'revisit' }] : []),
  ],
});
const timeline: DiagramSpec = {
  type: 'timeline',
  title: 'Timeline · a modelling cycle',
  events: [
    {
      id: 'one',
      label: 'Describe the observations',
      detail: 'Preserve the original measurements.',
      order: 1,
    },
    {
      id: 'two',
      label: 'State the assumptions',
      detail: 'Distinguish description from inference.',
      order: 2,
    },
    {
      id: 'three',
      label: 'Assess the model',
      detail: 'Check the interpretation against the evidence.',
      order: 3,
    },
  ],
};
const activity = (multiple: boolean): LearningActivity => ({
  kind: multiple ? 'question' : 'checkpoint',
  title: multiple ? 'Multiple choice · ownership' : 'Short text · ownership',
  prompt: 'After a String is passed by value to process, which binding owns it?',
  hints: [
    'Follow the move into the function.',
    'A move transfers ownership to the receiving binding.',
  ],
  ...(multiple
    ? {
        answerType: 'multiple_choice' as const,
        choices: [
          { id: 'A', label: 'The original binding in main' },
          { id: 'B', label: 'The binding inside process' },
          { id: 'C', label: 'Both bindings' },
        ],
      }
    : { answerType: 'short_text' as const }),
});
const contents: [MessageSurface['kind'], ChartSpec | DiagramSpec | LearningActivity][] = [
  ...(['bar', 'line', 'scatter', 'pie'] as const).map(
    (t) => ['chart', chart(t)] as [MessageSurface['kind'], ChartSpec],
  ),
  ['diagram', graph('flow')],
  ['diagram', graph('hierarchy')],
  ['diagram', timeline],
  ['learning_activity', activity(false)],
  ['learning_activity', activity(true)],
];
export const surfaceFixtures = contents.map(
  ([kind, payload], index) =>
    ({
      id: `surface-${index}`,
      messageId: `surface-message-${index}`,
      kind,
      payload,
      sequence: 0,
      createdAt: '2026-11-02T12:00:00Z',
    }) as MessageSurface,
);
