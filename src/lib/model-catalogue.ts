import type { Model } from './types';

export function catalogueGroups(models: Model[], query: string) {
  const search = query.toLowerCase().trim();
  const matches = models
    .filter((model) =>
      `${model.providerId === 'openai' ? 'OpenAI Direct' : 'OpenRouter'} ${model.name} ${model.id}`
        .toLowerCase()
        .includes(search),
    )
    .sort((a, b) => a.name.localeCompare(b.name));
  return {
    knownDirect: matches.filter(
      (model) => model.providerId === 'openai' && model.responsesCompatible === true,
    ),
    openRouter: matches.filter((model) => model.providerId === 'openrouter'),
    unverifiedDirect: matches.filter(
      (model) => model.providerId === 'openai' && model.responsesCompatible !== true,
    ),
  };
}

export function tokenLimit(value: number | null | undefined): string {
  if (value == null) return 'Unknown';
  return value >= 1_000_000
    ? `${(value / 1_000_000).toFixed(2).replace(/\.00$/, '')}M`
    : value >= 1000
      ? `${Math.round(value / (value % 1024 === 0 ? 1024 : 1000))}K`
      : String(value);
}

export function modelPrices(model: Model): string[] {
  const pricing =
    model.metadata?.pricing ??
    (model.providerId === 'openrouter'
      ? {
          prompt: model.promptPrice ?? undefined,
          completion: model.completionPrice ?? undefined,
        }
      : undefined);
  if (!pricing) return [];
  const perMillion = (value: number | string | undefined, perToken: boolean) => {
    if (value === undefined) return null;
    const rate = Number(value) * (perToken ? 1_000_000 : 1);
    return Number.isFinite(rate) && rate >= 0 ? `$${rate.toFixed(rate < 0.01 ? 3 : 2)}/M` : null;
  };
  const router = model.providerId === 'openrouter';
  const rates = [
    ['input', perMillion(router ? pricing.prompt : pricing.input, router)],
    ['cached', perMillion(router ? pricing.input_cache_read : pricing.cachedInput, router)],
    ['cache write', perMillion(router ? pricing.input_cache_write : pricing.cacheWrite, router)],
    ['output', perMillion(router ? pricing.completion : pricing.output, router)],
  ];
  return rates.flatMap(([name, rate]) => (rate ? [`${rate} ${name}`] : []));
}
