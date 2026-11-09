import type { Model } from './types';

export function catalogueGroups(models: Model[], query: string) {
  const search = query.toLowerCase().trim();
  const matches = models
    .filter((model) => matchesSearch(model, search))
    .sort((a, b) => a.name.localeCompare(b.name));
  return {
    knownDirect: matches.filter(
      (model) => model.providerId === 'openai' && model.responsesCompatible === true,
    ),
    openRouter: matches.filter(
      (model) => model.providerId === 'openrouter' && textConversationModel(model),
    ),
    unverifiedDirect: matches.filter(
      (model) => model.providerId === 'openai' && model.responsesCompatible !== true,
    ),
  };
}

export function tokenLimit(value: number | null | undefined): string {
  if (!validTokenLimit(value)) return 'Unknown';
  // Tokens are counts, not binary storage units. Do not round a ceiling upwards.
  return value % 1_000_000 === 0
    ? `${value / 1_000_000}M`
    : value % 1000 === 0
      ? `${value / 1000}K`
      : value.toLocaleString('en-GB');
}

export function validTokenLimit(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0;
}

export function modelPrices(model: Model): string[] {
  const pricing = model.metadata?.pricing;
  const perMillion = (value: unknown, perToken: boolean) => {
    const parsed = priceNumber(value);
    if (parsed === null) return null;
    const rate = parsed * (perToken ? 1_000_000 : 1);
    return Number.isFinite(rate) ? `$${formatRate(rate)}/M` : null;
  };
  const router = model.providerId === 'openrouter';
  const rates = [
    ['input', perMillion(tokenPrice(model, 'input'), false)],
    ['cached', perMillion(router ? pricing?.input_cache_read : pricing?.cachedInput, router)],
    ['cache write', perMillion(router ? pricing?.input_cache_write : pricing?.cacheWrite, router)],
    ['output', perMillion(tokenPrice(model, 'output'), false)],
  ];
  return rates.flatMap(([name, rate]) => (rate ? [`${rate} ${name}`] : []));
}

/** Reject absent, blank, negative and non-numeric rates rather than coercing them to zero. */
export function priceNumber(value: unknown): number | null {
  if (typeof value !== 'number' && typeof value !== 'string') return null;
  if (typeof value === 'string' && !/^(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(value.trim()))
    return null;
  const number = Number(value);
  if (typeof value === 'string' && number === 0 && /[1-9]/.test(value.trim().split(/[eE]/)[0]))
    return null;
  return Number.isFinite(number) && number >= 0 ? number : null;
}

export function formatRate(value: number): string {
  return value > 0 && value < 0.000001
    ? value.toExponential(2)
    : value.toLocaleString('en-GB', { minimumFractionDigits: 2, maximumFractionDigits: 8 });
}

export function tokenPrice(model: Model, direction: 'input' | 'output'): number | null {
  const pricing = model.metadata?.pricing;
  const value =
    model.providerId === 'openrouter'
      ? (pricing?.[direction === 'input' ? 'prompt' : 'completion'] ??
        (direction === 'input' ? model.promptPrice : model.completionPrice))
      : pricing?.[direction];
  const rate = priceNumber(value);
  if (rate === null) return null;
  const perMillion = rate * (model.providerId === 'openrouter' ? 1_000_000 : 1);
  return Number.isFinite(perMillion) ? perMillion : null;
}

export function freeTokenPricing(model: Model): boolean {
  if (tokenPrice(model, 'input') !== 0 || tokenPrice(model, 'output') !== 0) return false;
  const pricing = model.metadata?.pricing;
  if (
    model.metadata?.pricingRulesUnknown ||
    (pricing?.overrides !== undefined && !Array.isArray(pricing.overrides))
  )
    return false;
  // A zero headline is insufficient when another published charge exists.
  if (
    pricing &&
    Object.entries(pricing).some(
      ([key, value]) => !['overrides', 'longContext'].includes(key) && priceNumber(value) !== 0,
    )
  )
    return false;
  // Conditional rates cannot become an unconditional promise of free tokens.
  if (
    pricing?.overrides?.some(
      (rule) =>
        !rule ||
        typeof rule !== 'object' ||
        Array.isArray(rule) ||
        Object.entries(rule).some(([key, value]) =>
          ['min_prompt_tokens', 'utc_start', 'utc_end', 'utc_days'].includes(key)
            ? false
            : ![
                'prompt',
                'completion',
                'request',
                'image',
                'web_search',
                'internal_reasoning',
                'input_cache_read',
                'input_cache_write',
                'input_cache_write_1h',
              ].includes(key) || priceNumber(value) !== 0,
        ),
    )
  )
    return false;
  const long = pricing?.longContext;
  return (
    !long ||
    (priceNumber(long.input) === 0 &&
      priceNumber(long.output) === 0 &&
      (long.cachedInput === undefined || priceNumber(long.cachedInput) === 0) &&
      (long.cacheWrite === undefined || priceNumber(long.cacheWrite) === 0))
  );
}

export function modelAuthor(model: Model): string | null {
  if (model.providerId === 'openai') return 'OpenAI';
  return (
    (typeof model.metadata?.author === 'string' ? model.metadata.author.trim() : '') ||
    (model.providerId === 'openrouter' && model.id.includes('/') ? model.id.split('/')[0] : null)
  );
}

export function modelModalities(model: Model, direction: 'input' | 'output'): string[] {
  const values = model.metadata?.[direction === 'input' ? 'inputModalities' : 'outputModalities'];
  return Array.isArray(values)
    ? values.filter((value) => typeof value === 'string' && value.trim())
    : [];
}

export function matchesSearch(model: Model, query: string): boolean {
  const text =
    `${model.providerId === 'openai' ? 'OpenAI Direct' : 'OpenRouter'} ${model.name} ${model.id} ${modelAuthor(model) ?? ''} ${model.metadata?.description ?? ''}`.toLowerCase();
  return query
    .toLowerCase()
    .trim()
    .split(/\s+/)
    .every((term) => text.includes(term));
}

export function toolCapability(model: Model): boolean | null {
  return model.metadata?.tools?.supportsFunctions === true ||
    model.supportedParameters?.includes('tools')
    ? true
    : model.metadata?.tools?.supportsFunctions === false
      ? false
      : null;
}

/** Cached JSON is untrusted, including records written by older mappers. */
export function reasoningEfforts(model: Model): string[] {
  const values = [model.reasoning?.supported_efforts, model.metadata?.controls?.reasoningEfforts];
  return [
    ...new Set(
      values.flatMap((value) =>
        Array.isArray(value)
          ? value.filter((effort) => typeof effort === 'string' && effort.trim())
          : [],
      ),
    ),
  ];
}

export function reasoningCapability(model: Model): boolean | null {
  return reasoningEfforts(model).length ||
    model.supportedParameters?.some((p) => p === 'reasoning' || p === 'include_reasoning')
    ? true
    : null;
}

/** OpenRouter cache rows were already restricted to text by the adapter.
 * Direct entries require the existing documented Responses capability registry. */
export function textConversationModel(model: Model): boolean {
  if (model.providerId === 'openai') return model.responsesCompatible === true;
  const inputModalities = modelModalities(model, 'input');
  const outputModalities = modelModalities(model, 'output');
  return (
    (!inputModalities.length || inputModalities.includes('text')) &&
    (!outputModalities.length || outputModalities.includes('text'))
  );
}

export type ModelSort = 'name' | 'context' | 'input' | 'output' | 'newest';
export interface CatalogueFilter {
  query?: string;
  provider?: string;
  input?: string;
  tools?: boolean;
  reasoning?: boolean;
  free?: boolean;
  sort?: ModelSort;
}

/** Sort unknown values last in either direction, with a deterministic name/ID tie break. */
export function exploreModels(models: Model[], filter: CatalogueFilter = {}): Model[] {
  const positive = (n: number | null | undefined) =>
    typeof n === 'number' && Number.isFinite(n) && n > 0 ? n : null;
  return models
    .filter(
      (model) =>
        textConversationModel(model) &&
        matchesSearch(model, filter.query ?? '') &&
        (!filter.provider || model.providerId === filter.provider) &&
        (!filter.input || modelModalities(model, 'input').includes(filter.input)) &&
        (!filter.tools || toolCapability(model) === true) &&
        (!filter.reasoning || reasoningCapability(model) === true) &&
        (!filter.free || freeTokenPricing(model)),
    )
    .sort((a, b) => {
      const nameOrder =
        a.name.localeCompare(b.name) ||
        a.providerId.localeCompare(b.providerId) ||
        a.id.localeCompare(b.id);
      if (!filter.sort || filter.sort === 'name') return nameOrder;
      const value = (model: Model) =>
        filter.sort === 'context'
          ? positive(model.contextLength)
          : filter.sort === 'newest'
            ? positive(model.metadata?.created)
            : tokenPrice(model, filter.sort === 'output' ? 'output' : 'input');
      const left = value(a),
        right = value(b);
      if (left === null) return right === null ? nameOrder : 1;
      if (right === null) return -1;
      return (
        (filter.sort === 'context' || filter.sort === 'newest' ? right - left : left - right) ||
        nameOrder
      );
    });
}

export function catalogueStale(models: Model[], now = Date.now()): boolean {
  return models.some(
    (model) =>
      model.metadata?.catalogueCredentialChanged === true ||
      !Number.isFinite(Date.parse(model.fetchedAt)) ||
      now - Date.parse(model.fetchedAt) > 86_400_000 ||
      // Mirrored by CATALOGUE_REVISION in db/models.rs. Only acquisition stamps
      // this revision; local capability overlays must never upgrade stale rows.
      !Number.isInteger(model.metadata?.catalogueRevision) ||
      (model.metadata?.catalogueRevision ?? 0) < 1,
  );
}

export function catalogueDate(value: string | number | null | undefined): string {
  if ((typeof value !== 'string' && typeof value !== 'number') || value === '') return 'Unknown';
  const monthOnly = typeof value === 'string' && /^\d{4}-\d{2}$/.test(value);
  const date = new Date(typeof value === 'number' ? value * 1000 : value);
  return Number.isFinite(date.getTime())
    ? date.toLocaleDateString('en-GB', {
        day: monthOnly ? undefined : 'numeric',
        month: 'short',
        year: 'numeric',
        timeZone: 'UTC',
      })
    : 'Unknown';
}

export function tokenPriceSummary(model: Model): string {
  if (tokenPrice(model, 'input') === null && tokenPrice(model, 'output') === null)
    return 'Token pricing unavailable';
  const summary = (['input', 'output'] as const)
    .map((direction) => {
      const rate = tokenPrice(model, direction);
      return rate === null
        ? `${direction === 'input' ? 'Input' : 'Output'} price unknown`
        : `$${formatRate(rate)}/M ${direction}`;
    })
    .join(' · ');
  return `${summary}${conditionalPricing(model) ? ' · Conditional pricing' : ''}`;
}

export function conditionalPricing(model: Model): boolean {
  const pricing = model.metadata?.pricing;
  return !!(
    model.metadata?.pricingRulesUnknown ||
    pricing?.longContext ||
    (pricing?.overrides !== undefined &&
      (!Array.isArray(pricing.overrides) || pricing.overrides.length))
  );
}

export function catalogueTimestamp(value: string | null | undefined): string {
  if (!value) return 'Unknown';
  const date = new Date(value);
  return Number.isFinite(date.getTime())
    ? `${date.toLocaleString('en-GB', { timeZone: 'UTC' })} UTC`
    : 'Unknown';
}
