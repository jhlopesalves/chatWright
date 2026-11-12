import type { MessageSurface, RequestMode } from './surfaces';
export type { RequestMode, MessageSurface } from './surfaces';
export interface Settings {
  personalInstructions: string;
  monthlyBudget: number | null;
  hasOpenrouterKey: boolean;
  hasOpenaiKey: boolean;
  openrouterSearchEngine?: OpenrouterSearchEngine;
  maxWebToolCalls?: WebToolLimit;
}
export type WebMode = 'off' | 'auto';
export type OpenrouterSearchEngine = 'auto' | 'native' | 'exa' | 'parallel' | 'perplexity';
export type WebToolLimit = 1 | 3 | 5;
export type ProviderId = 'openrouter' | 'openai';
export const providerName = (id: string) => (id === 'openai' ? 'OpenAI Direct' : 'OpenRouter');
export interface GenerationSettings {
  temperature?: number;
  top_p?: number;
  max_completion_tokens?: number;
  reasoning?: { effort?: string; max_tokens?: number };
}
export interface Assistant {
  id: string;
  name: string;
  description: string;
  avatar: string;
  instructions: string;
  providerId: ProviderId;
  modelId: string;
  generationSettings: GenerationSettings;
  createdAt: string;
  updatedAt: string;
}
export interface AssistantInput extends Omit<Assistant, 'id' | 'createdAt' | 'updatedAt'> {
  id?: string;
}
export interface Folder {
  id: string;
  name: string;
  createdAt: string;
}
export interface Conversation {
  id: string;
  assistantId: string | null;
  title: string;
  folderId: string | null;
  pinned: boolean;
  archived: boolean;
  providerId: ProviderId;
  modelId: string;
  generationSettings: GenerationSettings;
  createdAt: string;
  updatedAt: string;
  branchedFromConversationId?: string | null;
  branchedFromMessageId?: string | null;
  webMode?: WebMode;
}
export type ConversationAction = 'rename' | 'pin' | 'archive' | 'move' | 'delete';
export interface StartChatInput {
  assistantId: string | null;
  folderId: string | null;
  providerId: ProviderId;
  modelId: string;
  generationSettings: GenerationSettings;
  webMode?: WebMode;
}
export interface StartedChat {
  conversation: Conversation;
  user: Message;
}
export type ConversationPatch = Partial<
  Pick<
    Conversation,
    | 'title'
    | 'folderId'
    | 'pinned'
    | 'archived'
    | 'providerId'
    | 'modelId'
    | 'generationSettings'
    | 'webMode'
  >
>;
export interface MessagePage {
  messages: Message[];
  hasMoreBefore: boolean;
  hasMoreAfter: boolean;
  beforeCursor: string | null;
  afterCursor: string | null;
  historyInput: Pick<Attachment, 'kind' | 'originalName'>[];
}
export interface MessagePageInput {
  before?: string;
  after?: string;
  around?: string;
  limit?: number;
}
export interface Message {
  id: string;
  conversationId: string;
  role: 'user' | 'assistant';
  content: string;
  status: 'complete' | 'partial' | 'failed';
  createdAt: string;
  providerId: ProviderId | null;
  modelId: string | null;
  promptTokens: number | null;
  completionTokens: number | null;
  reasoningTokens: number | null;
  costUsd: number | null;
  cachedInputTokens: number | null;
  cacheWriteInputTokens: number | null;
  totalTokens: number | null;
  serviceTier: string | null;
  reportedCostUsd: number | null;
  estimatedCostUsd: number | null;
  costSource: 'provider-reported' | 'local-estimate' | 'mixed-accounted' | null;
  pricingSnapshot: {
    incomplete?: boolean;
    usageIncomplete?: boolean;
    provenance?: ModelProvenance;
    applied?: unknown;
    model?: { provenance?: ModelProvenance } | null;
  } | null;
  requestId: string | null;
  error: string | null;
  attachments?: Attachment[];
  /** Compatibility field; provenance and usageLocal carry distinct semantics. */
  historyCopy?: boolean;
  /** Persisted SQLite identity; stream overlays retain this metadata. */
  position: number;
  predecessorId: string | null;
  provenance: 'local' | 'branch_copy' | 'imported' | 'legacy_unknown';
  usageLocal: boolean;
  toolRuns?: ToolRun[];
  requestModes?: RequestMode[];
  studyResponse?: boolean;
  surfaces?: MessageSurface[];
  web?: WebResult | null;
}
export interface ToolRun {
  id: string;
  callId: string;
  toolName: string;
  arguments: unknown;
  result: unknown | null;
  status: 'requested' | 'running' | 'complete' | 'failed' | 'cancelled';
  sequence: number;
  providerRequestId: string | null;
  startedAt: string;
  finishedAt: string | null;
  error: string | null;
}
export interface WebSource {
  id: string;
  url: string;
  title: string | null;
  position: number;
  cited: boolean;
}
export interface Citation {
  sourceId: string;
  /** Offsets in the canonical Markdown source, measured in Unicode scalar values. */
  startIndex: number | null;
  endIndex: number | null;
  position: number;
  indexUnit: 'unicode-scalar';
}
export interface WebActivity {
  providerId: ProviderId;
  action: string;
  engine: string | null;
  query: string | null;
  url: string | null;
  toolCallId: string | null;
  sequence: number;
}
export interface WebCost {
  reportedCostUsd: number | null;
  estimatedCostUsd: number | null;
  costSource: 'provider-reported' | 'local-estimate' | 'mixed-accounted' | null;
  includedInReportedTotal: boolean;
  unknown: boolean;
  pricingSnapshot: Record<string, unknown> | null;
}
export interface WebResult {
  enabled: boolean;
  used: boolean;
  sources: WebSource[];
  citations: Citation[];
  activity: WebActivity[];
  searchCalls: number | null;
  fetchCalls: number | null;
  warning: string | null;
  cost: WebCost;
}
export type AttachmentKind = 'text' | 'document' | 'spreadsheet' | 'presentation' | 'image' | 'pdf';
export interface Attachment {
  id: string;
  originalName: string;
  mimeType: string;
  kind: AttachmentKind;
  sizeBytes: number;
  sha256: string;
  createdAt: string;
}
export interface Model {
  providerId: ProviderId;
  id: string;
  name: string;
  contextLength: number | null;
  promptPrice: string | null;
  completionPrice: string | null;
  supportedParameters: string[];
  reasoning: {
    supported_efforts?: string[] | null;
    supports_max_tokens?: boolean;
    mandatory?: boolean;
    sampling_requires_none?: boolean;
  } | null;
  responsesCompatible: boolean | null;
  fetchedAt: string;
  metadata: ModelMetadata;
}
export interface ModelProvenance {
  kind: 'openrouter-api' | 'openai-documentation' | 'openai-models-api';
  confidence: 'provider-reported' | 'documented' | 'unknown';
  sourceUrl?: string;
  fetchedAt?: string;
  verifiedAt?: string;
}
export interface ModelControls {
  temperature?: { min: number; max: number } | null;
  topP?: { min: number; max: number } | null;
  maxOutput?: boolean;
  reasoningEfforts?: string[] | null;
  defaultReasoningEffort?: string | null;
  reasoningMandatory?: boolean;
  reasoningTokenBudget?: boolean;
  samplingRequiresNone?: boolean;
}
export interface ModelPricing {
  input?: number;
  cachedInput?: number;
  cacheWrite?: number;
  output?: number;
  prompt?: string;
  completion?: string;
  input_cache_read?: string;
  input_cache_write?: string;
  longContext?: {
    threshold: number;
    input: number;
    cachedInput?: number;
    cacheWrite?: number;
    output: number;
  };
  /** OpenRouter rates are USD per token/request/unit; Direct rates are per million tokens. */
  request?: string;
  image?: string;
  web_search?: string;
  internal_reasoning?: string;
  input_cache_write_1h?: string;
  overrides?: {
    [key: string]: unknown;
    min_prompt_tokens?: number;
    utc_start?: number;
    utc_end?: number;
    utc_days?: string[];
    prompt?: string;
    completion?: string;
    input_cache_read?: string;
    input_cache_write?: string;
  }[];
}
export interface ModelMetadata {
  /** Version of acquired catalogue metadata, independent of optional provider facts. */
  catalogueRevision?: number | null;
  /** Cached records have not been refreshed under the saved provider configuration. */
  catalogueCredentialChanged?: boolean;
  description?: string | null;
  created?: number | null;
  knowledgeCutoff?: string | null;
  expirationDate?: string | null;
  canonicalSlug?: string | null;
  author?: string | null;
  authorSource?: 'model-id-namespace';
  outputModalities?: string[];
  supportedParametersKnown?: boolean;
  pricingRulesUnknown?: boolean;
  tools?: { supportsFunctions: boolean | null; capabilitySource?: ModelProvenance };
  web?: {
    supportsTools: boolean | null;
    supportsWebSearch: boolean | null;
    capabilitySource?: ModelProvenance;
  };
  inputModalities?: string[];
  inputProvenance?: { sourceUrl: string; fileSourceUrl?: string; verifiedAt: string };
  maxOutputTokens?: number | null;
  controls?: ModelControls;
  pricing?: ModelPricing;
  provenance?: ModelProvenance;
}
export interface UsageSummary {
  webSearchCount?: number;
  webResponseCount?: number;
  webEnabledResponseCount?: number;
  reportedWebCostUsd?: number;
  estimatedWebCostUsd?: number;
  unknownWebCostCount?: number;
  inseparableWebCostCount?: number;
  promptTokens: number;
  completionTokens: number;
  reasoningTokens: number;
  cachedInputTokens: number;
  cacheWriteInputTokens: number;
  costUsd: number;
  reportedCostUsd: number;
  estimatedCostUsd: number;
  unknownCostCount: number;
  byModel: {
    providerId: ProviderId;
    modelId: string;
    promptTokens: number;
    completionTokens: number;
    cachedInputTokens: number;
    cacheWriteInputTokens: number;
    costUsd: number;
    reportedCostUsd: number;
    estimatedCostUsd: number;
    unknownCostCount: number;
  }[];
}
export interface StreamEvent {
  conversationId: string;
  messageId: string;
  delta: string;
  done: boolean;
  error: string | null;
  webStatus?: string | null;
}
export interface SendResult {
  user: Message | null;
  assistant: Message;
}

export interface SearchResult {
  conversationId: string;
  messageId: string | null;
  title: string;
  snippet: string;
  category: 'metadata' | 'message' | 'attachment';
  createdAt: string;
}
