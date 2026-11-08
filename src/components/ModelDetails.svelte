<script lang="ts">
  import type { Model } from '../lib/types';
  import { providerName } from '../lib/types';
  import { inputDescription } from '../lib/attachments';
  import {
    modelPrices,
    tokenPrice,
    tokenLimit,
    modelAuthor,
    toolCapability,
    reasoningCapability,
    catalogueDate,
    catalogueTimestamp,
    priceNumber,
    formatRate,
  } from '../lib/model-catalogue';
  export let model: Model;
  export let expanded = false;
  const capability = (value: boolean | null) =>
    value === true ? 'Supported' : value === false ? 'Not supported' : 'Unknown';
  $: pricing = model.metadata?.pricing;
  $: pricingRules = Array.isArray(pricing?.overrides) ? pricing.overrides : [];
  $: otherRates =
    model.providerId === 'openrouter' && pricing
      ? Object.entries(pricing).filter(
          ([key]) =>
            ![
              'prompt',
              'completion',
              'input_cache_read',
              'input_cache_write',
              'overrides',
            ].includes(key),
        )
      : [];
</script>

<details class="picker-details" class:expanded-details={expanded} open={expanded}>
  <summary>{expanded ? 'Technical details' : `Model details · ${model.name}`}</summary>
  {#if expanded}
    <p class="model-description">
      {model.metadata?.description || 'Description unavailable from this catalogue.'}
    </p>
    <p class="hint">
      {model.providerId === 'openrouter'
        ? 'Description and technical facts reported by OpenRouter.'
        : 'Capabilities and prices from ChatWright’s documented OpenAI Direct registry.'}
    </p>
  {/if}
  {#if !expanded}<p>{inputDescription(model)}</p>{/if}
  <dl class="model-fact-grid">
    <div>
      <dt>Provider route</dt>
      <dd>{providerName(model.providerId)}</dd>
    </div>
    <div>
      <dt>Model ID</dt>
      <dd><code>{model.id}</code></dd>
    </div>
    {#if expanded}
      <div>
        <dt>Author namespace</dt>
        <dd>{modelAuthor(model) ?? 'Unknown'}{modelAuthor(model) ? ' (model ID)' : ''}</dd>
      </div>
      <div>
        <dt>Canonical ID</dt>
        <dd>{model.metadata?.canonicalSlug ?? 'Unknown'}</dd>
      </div>
    {/if}
    <div>
      <dt>Context window</dt>
      <dd>{tokenLimit(model.contextLength)} tokens</dd>
    </div>
    <div>
      <dt>Maximum output</dt>
      <dd>{tokenLimit(model.metadata?.maxOutputTokens)} tokens</dd>
    </div>
    <div>
      <dt>Provider input modalities</dt>
      <dd>{model.metadata?.inputModalities?.join(', ') || 'Unknown'}</dd>
    </div>
    <div>
      <dt>Provider output modalities</dt>
      <dd>{model.metadata?.outputModalities?.join(', ') || 'Unknown'}</dd>
    </div>
    <div>
      <dt>Tool calling</dt>
      <dd>{capability(toolCapability(model))}</dd>
    </div>
    <div>
      <dt>Reasoning</dt>
      <dd>
        {capability(reasoningCapability(model))}{reasoningCapability(model) === true &&
        !model.reasoning?.supported_efforts?.length &&
        !model.metadata?.controls?.reasoningEfforts?.length
          ? ' (provider parameter metadata)'
          : ''}{model.reasoning?.supported_efforts?.length
          ? ` · ${model.reasoning.supported_efforts.join(', ')}`
          : ''}
      </dd>
    </div>
  </dl>
  {#if expanded}<p class="hint">
      ChatWright uses text responses, local tools where supported, and supported image/PDF inputs.
      Provider modalities do not enable audio, video or image generation. Output shares the context
      window with input.
    </p>{/if}
  <p>{modelPrices(model).join(' · ') || 'Pricing unavailable'}</p>
  {#if expanded}
    {#if tokenPrice(model, 'input') === null}<p class="hint">Input token price: Unknown</p>{/if}
    {#if tokenPrice(model, 'output') === null}<p class="hint">Output token price: Unknown</p>{/if}
    {#each otherRates as [key, value]}<p class="hint">
        {key}: {priceNumber(value) === null
          ? 'Unknown'
          : `$${formatRate(priceNumber(value)!)} USD per ${key === 'request' ? 'request' : key === 'image' ? 'image' : key === 'web_search' ? 'search' : ['internal_reasoning', 'input_cache_write_1h'].includes(key) ? 'token' : 'provider unit (unspecified)'}`}
      </p>{/each}
    {#if pricing?.longContext}<p class="hint">
        Above {pricing.longContext.threshold.toLocaleString('en-GB')} input tokens: ${formatRate(
          pricing.longContext.input,
        )}/M input · ${formatRate(pricing.longContext.output)}/M output{pricing.longContext
          .cachedInput !== undefined
          ? ` · $${formatRate(pricing.longContext.cachedInput)}/M cached input`
          : ''}{pricing.longContext.cacheWrite !== undefined
          ? ` · $${formatRate(pricing.longContext.cacheWrite)}/M cache write`
          : ''}.
      </p>{/if}
    {#if model.metadata?.pricingRulesUnknown}<p class="hint">
        Some provider pricing rules are unknown or malformed. Pricing is incomplete.
      </p>{/if}
    {#if pricingRules.length}
      <div class="pricing-rules">
        <h4>Conditional pricing</h4>
        <p class="hint">
          Provider rules below use USD per token/request/unit. All conditions in a rule must match;
          later rules override earlier values. Unknown conditions are retained for inspection.
        </p>
        {#each pricingRules as rule, index}<details>
            <summary>Rule {index + 1}</summary>
            <pre>{JSON.stringify(rule, null, 2)}</pre>
          </details>{/each}
      </div>
    {/if}
    <p class="hint">
      Catalogue prices may change and may vary by endpoint or pricing rule. Additional request,
      input and search charges may apply. Unknown charges are not zero.
    </p>
  {/if}
  <p>Supported parameters: {model.supportedParameters.join(', ') || 'Unknown'}</p>
  {#if expanded}<dl class="model-fact-grid">
      <div>
        <dt>Added to catalogue</dt>
        <dd>{catalogueDate(model.metadata?.created)}</dd>
      </div>
      <div>
        <dt>Knowledge cutoff</dt>
        <dd>{catalogueDate(model.metadata?.knowledgeCutoff)}</dd>
      </div>
      <div>
        <dt>Expiration date</dt>
        <dd>{catalogueDate(model.metadata?.expirationDate)}</dd>
      </div>
    </dl>{/if}
  <p class="model-provenance">
    Source: {model.metadata?.provenance?.kind ?? 'Unknown'} · {model.metadata?.provenance
      ?.confidence ?? 'unknown'}{model.metadata?.provenance?.verifiedAt
      ? ` · documentation verified ${catalogueDate(model.metadata.provenance.verifiedAt)}`
      : ''} · fetched {catalogueTimestamp(model.fetchedAt)}
    {#if expanded}<br />{model.metadata?.provenance?.sourceUrl ?? 'Source URL unknown'}{/if}
  </p>
</details>
