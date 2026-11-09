/** Authored offline demonstration data, shared by browser QA and native captures.
 * Model facts come from the application's checked-in documentation snapshot;
 * conversations and numerical examples are synthetic, with no inference calls.
 */
import snapshot from '../src-tauri/src/providers/openai-models.json';
import type { Assistant, Conversation, Message, Model } from '../src/lib/types';
import type { MessageSurface } from '../src/lib/surfaces';
import { webConversation, webMessage } from './web-fixtures';
import { explorerModels } from './model-explorer-fixtures';

const timestamp = '2026-11-09T12:00:00Z';
export const showcaseModels: Model[] = [
  ...snapshot.slice(0, 5).map((entry): Model => ({
    providerId: 'openai',
    id: entry.id,
    name: entry.name,
    contextLength: entry.contextLength,
    promptPrice: null,
    completionPrice: null,
    supportedParameters: ['tools'],
    reasoning: { supported_efforts: entry.efforts },
    responsesCompatible: true,
    fetchedAt: timestamp,
    metadata: {
      catalogueRevision: 1,
      inputModalities: entry.inputModalities,
      outputModalities: ['text'],
      maxOutputTokens: entry.maxOutputTokens,
      pricing: entry.pricing,
      tools: entry.tools,
      web: entry.web,
      provenance: {
        kind: 'openai-documentation',
        confidence: 'documented',
        sourceUrl: entry.sourceUrl,
        verifiedAt: entry.verifiedAt,
      },
    },
  })),
  ...explorerModels
    .filter((model) => model.providerId === 'openrouter')
    .map((model) => ({
      ...model,
      fetchedAt: timestamp,
      metadata: { ...model.metadata, catalogueRevision: 1 },
    })),
];
export const showcaseConversations: Conversation[] = [
  'Regression assumptions',
  'Visualising corpus frequencies',
  'Corpus sampling notes',
  'Parsing a JSON corpus',
  'Ownership and borrowing',
].map((title, index) => ({
  ...webConversation,
  id: `demo-${index}`,
  title,
  providerId: 'openai',
  modelId: showcaseModels[0].id,
  webMode: 'off',
  folderId: index >= 2 ? 'methods' : null,
  createdAt: timestamp,
  updatedAt: new Date(Date.parse(timestamp) - index * 60000).toISOString(),
}));
export const showcaseAssistants: Assistant[] = ['Research methods', 'Code review'].map(
  (name, index) => ({
    id: `demo-assistant-${index}`,
    name,
    description: 'Offline demonstration assistant',
    avatar: '',
    instructions: '',
    providerId: 'openai',
    modelId: showcaseModels[0].id,
    generationSettings: {},
    createdAt: timestamp,
    updatedAt: timestamp,
  }),
);
const message = (chat: number, role: 'user' | 'assistant', content: string): Message => ({
  ...webMessage,
  id: `demo-${chat}-${role}`,
  conversationId: `demo-${chat}`,
  role,
  content,
  createdAt: timestamp,
  providerId: role === 'assistant' ? 'openai' : null,
  modelId: role === 'assistant' ? showcaseModels[0].id : null,
  promptTokens: null,
  completionTokens: null,
  totalTokens: null,
  costUsd: null,
  reportedCostUsd: null,
  costSource: null,
  requestId: null,
  attachments: [],
  web: null,
});
const surfaces: MessageSurface[] = [
  {
    id: 'demo-frequency-chart',
    messageId: 'demo-1-assistant',
    kind: 'chart',
    sequence: 0,
    createdAt: timestamp,
    payload: {
      type: 'bar',
      title: 'Comparing two registers',
      description: 'Synthetic counts per 10,000 tokens. Each corpus contains 100,000 tokens.',
      xLabel: 'Linguistic feature',
      series: [
        { label: 'Conversation', valueFormat: 'raw' },
        { label: 'Academic prose', valueFormat: 'raw' },
      ],
      data: [
        { x: 'Pronouns', values: [240, 65] },
        { x: 'Nouns', values: [180, 310] },
        { x: 'Past tense', values: [95, 40] },
        { x: 'Passives', values: [12, 55] },
      ],
    },
  },
  {
    id: 'demo-frequency-checkpoint',
    messageId: 'demo-1-assistant',
    kind: 'learning_activity',
    sequence: 1,
    createdAt: timestamp,
    payload: {
      kind: 'checkpoint',
      title: 'Check your interpretation',
      prompt: 'Can these descriptive differences establish a register effect by themselves?',
      answerType: 'short_text',
      hints: ['Consider how documents were sampled and whether observations are independent.'],
    },
  },
];
export const showcaseMessages: Message[] = [
  message(
    0,
    'user',
    'Explain the assumptions behind least squares, with the estimator and a short Python example.',
  ),
  message(
    0,
    'assistant',
    String.raw`## From a fitted line to an inference

For a full-rank design matrix, the least-squares estimate is

\[\hat{\beta} = (X^{\mathsf{T}}X)^{-1}X^{\mathsf{T}}y.\]

Fitting minimises squared residuals. Interpreting uncertainty requires additional assumptions.

| Assumption | What to check |
| --- | --- |
| Conditional mean | Does the model capture the pattern? |
| Independent errors | Does the sampling design justify it? |
| Constant variance | Does residual spread change with fitted values? |

` +
      '```python\nimport numpy as np\n\nbeta, *_ = np.linalg.lstsq(X, y, rcond=None)\nresiduals = y - X @ beta\n```' +
      '\n\nUse a stable numerical solver rather than explicitly inverting the matrix.',
  ),
  {
    ...message(
      1,
      'user',
      'Compare these two registers visually, then give me a checkpoint to test my interpretation.',
    ),
    requestModes: ['study', 'visual'],
  },
  {
    ...message(
      1,
      'assistant',
      'The chart compares normalised frequencies in two synthetic corpora. Treat the differences as descriptive evidence.',
    ),
    surfaces,
  },
];
export const showcase = {
  synthetic: true,
  models: showcaseModels,
  conversations: showcaseConversations,
  assistants: showcaseAssistants,
  folders: [{ id: 'methods', name: 'Methods notebook', createdAt: timestamp }],
  messages: showcaseMessages,
};
