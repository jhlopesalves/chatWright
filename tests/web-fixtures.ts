import type {
  Citation,
  Conversation,
  Message,
  Model,
  Settings,
  UsageSummary,
  WebResult,
  WebSource,
} from '../src/lib/types';

export const webSettings: Settings = {
  personalInstructions: '',
  monthlyBudget: 30,
  hasOpenrouterKey: true,
  hasOpenaiKey: true,
  openrouterSearchEngine: 'auto',
  maxWebToolCalls: 3,
};
export const webModel: Model = {
  providerId: 'openrouter',
  id: 'web-model',
  name: 'Web model',
  contextLength: 128000,
  promptPrice: null,
  completionPrice: null,
  supportedParameters: ['tools'],
  reasoning: null,
  responsesCompatible: null,
  fetchedAt: '2026-10-04',
  metadata: {
    inputModalities: ['text', 'image', 'file'],
    web: {
      supportsTools: true,
      supportsWebSearch: true,
      capabilitySource: {
        kind: 'openrouter-api',
        confidence: 'provider-reported',
        fetchedAt: '2026-10-04',
      },
    },
  },
};
export const incompatibleWebModel: Model = {
  ...webModel,
  id: 'text-model',
  name: 'Text model',
  supportedParameters: [],
  metadata: {
    inputModalities: ['text', 'file'],
    web: { supportsTools: false, supportsWebSearch: false },
  },
};
export const directWebModel: Model = {
  ...webModel,
  providerId: 'openai',
  id: 'gpt-6.1-sol',
  name: 'GPT-6.1 Sol',
  responsesCompatible: true,
  metadata: {
    ...webModel.metadata,
    web: {
      supportsTools: true,
      supportsWebSearch: true,
      capabilitySource: {
        kind: 'openai-documentation',
        confidence: 'documented',
        verifiedAt: '2026-10-04',
      },
    },
  },
};
export const webConversation: Conversation = {
  id: 'web-chat',
  title: 'Web research',
  assistantId: null,
  folderId: null,
  pinned: false,
  archived: false,
  providerId: 'openrouter',
  modelId: webModel.id,
  generationSettings: {},
  webMode: 'auto',
  createdAt: '2026-10-04',
  updatedAt: '2026-10-04',
};
export const offConversation: Conversation = {
  ...webConversation,
  id: 'off-chat',
  title: 'Ordinary chat',
  webMode: 'off',
  updatedAt: '2026-10-03',
};
export const webSource: WebSource = {
  id: 's1',
  title: 'Current documentation',
  url: 'https://example.org/documentation',
  position: 0,
  cited: true,
};
export const citation = (text: string, sourceId = 's1', position = 0): Citation => ({
  sourceId,
  startIndex: 0,
  endIndex: Array.from(text).length,
  position,
  indexUnit: 'unicode-scalar',
});
export const webResult: WebResult = {
  enabled: true,
  used: true,
  sources: [webSource],
  citations: [citation('Café 😀 𐐀 is current.')],
  activity: [
    {
      providerId: 'openrouter',
      action: 'search',
      engine: 'exa',
      query: 'current documentation',
      url: null,
      toolCallId: 'search-1',
      sequence: 0,
    },
  ],
  searchCalls: 1,
  fetchCalls: 0,
  warning: null,
  cost: {
    reportedCostUsd: null,
    estimatedCostUsd: null,
    costSource: null,
    includedInReportedTotal: true,
    unknown: false,
    pricingSnapshot: null,
  },
};
export const webMessage: Message = {
  id: 'answer',
  conversationId: webConversation.id,
  role: 'assistant',
  content: 'Café 😀 𐐀 is current.',
  status: 'complete',
  createdAt: '2026-10-04T12:00:00Z',
  providerId: 'openrouter',
  modelId: webModel.id,
  promptTokens: 1000,
  completionTokens: 100,
  reasoningTokens: null,
  cachedInputTokens: null,
  cacheWriteInputTokens: null,
  totalTokens: 1100,
  costUsd: 0.0274,
  serviceTier: null,
  reportedCostUsd: 0.0274,
  estimatedCostUsd: null,
  costSource: 'provider-reported',
  pricingSnapshot: null,
  requestId: 'fixture',
  error: null,
  web: webResult,
};
export const webUsage: UsageSummary = {
  promptTokens: 1000,
  completionTokens: 100,
  reasoningTokens: 0,
  cachedInputTokens: 0,
  cacheWriteInputTokens: 0,
  costUsd: 0.0274,
  reportedCostUsd: 0.0274,
  estimatedCostUsd: 0,
  unknownCostCount: 0,
  byModel: [],
  webSearchCount: 1,
  webResponseCount: 1,
  webEnabledResponseCount: 2,
  reportedWebCostUsd: 0,
  estimatedWebCostUsd: 0,
  unknownWebCostCount: 0,
  inseparableWebCostCount: 1,
};
