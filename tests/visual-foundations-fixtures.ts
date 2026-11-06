import type { UsageSummary } from '../src/lib/types';

/** Mixed accounting and all token subdivisions, with reconciled synthetic totals. */
export function visualFoundationsUsage(modelCount = 2): UsageSummary {
  const byModel: UsageSummary['byModel'] = Array.from({ length: modelCount }, (_, index) => ({
    providerId: index % 2 ? 'openai' : 'openrouter',
    modelId: `fixture/research-model-${index + 1}-extended-context`,
    promptTokens: 10000,
    completionTokens: 2000,
    cachedInputTokens: 4000,
    cacheWriteInputTokens: 1000,
    costUsd: 0.75,
    reportedCostUsd: 0.6,
    estimatedCostUsd: 0.15,
    unknownCostCount: index === 0 ? 1 : 0,
  }));
  return {
    promptTokens: modelCount * 10000,
    completionTokens: modelCount * 2000,
    reasoningTokens: modelCount * 300,
    cachedInputTokens: modelCount * 4000,
    cacheWriteInputTokens: modelCount * 1000,
    costUsd: modelCount * 0.75,
    reportedCostUsd: modelCount * 0.6,
    estimatedCostUsd: modelCount * 0.15,
    unknownCostCount: 1,
    webSearchCount: 3,
    webResponseCount: 1,
    webEnabledResponseCount: 2,
    reportedWebCostUsd: 0.01,
    estimatedWebCostUsd: 0.005,
    unknownWebCostCount: 1,
    inseparableWebCostCount: 1,
    byModel,
  };
}
