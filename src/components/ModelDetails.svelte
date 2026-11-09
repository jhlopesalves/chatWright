<script lang="ts">
  import type { Model } from '../lib/types';
  import { providerName } from '../lib/types';
  import { inputDescription } from '../lib/attachments';
  import {
    modelPrices,
    modelModalities,
    tokenPrice,
    tokenLimit,
    validTokenLimit,
    modelAuthor,
    toolCapability,
    reasoningCapability,
    reasoningEfforts,
    catalogueDate,
    catalogueTimestamp,
    conditionalPricing,
    priceNumber,
    formatRate,
  } from '../lib/model-catalogue';
  export let model: Model;
  export let expanded = false;
  export let showDescription = true;
  const capability = (value: boolean | null) =>
    value === true ? 'Supported' : value === false ? 'Not supported' : 'Not reported';
  $: inputs = modelModalities(model, 'input');
  $: outputs = modelModalities(model, 'output');
  $: efforts = reasoningEfforts(model);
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
              'longContext',
            ].includes(key),
        )
      : [];
  $: missingFacts = [
    !validTokenLimit(model.contextLength) && 'context window',
    !validTokenLimit(model.metadata?.maxOutputTokens) && 'output limit',
    !inputs.length && 'input types',
    toolCapability(model) === null && 'tool calling',
    reasoningCapability(model) === null && 'reasoning',
  ].filter(Boolean);
  $: longContext = pricing?.longContext;
  const rate = (value: unknown, unit = '') => {
    const number = priceNumber(value);
    return number === null
      ? 'Not reported'
      : unit
        ? `${formatRate(number)} USD per ${unit}`
        : `$${formatRate(number)}`;
  };
</script>

{#if expanded}
  <div class="model-profile">
    {#if showDescription}
      <p class="model-description">
        {typeof model.metadata?.description === 'string' && model.metadata.description.trim()
          ? model.metadata.description
          : 'No description supplied by this catalogue.'}
      </p>
    {/if}
    <section class="model-spec-section" aria-label="Capabilities and limits">
      <h4>Capabilities and limits</h4>
      <dl class="model-fact-grid">
        {#if validTokenLimit(model.contextLength)}<div>
            <dt>Context window</dt>
            <dd>{tokenLimit(model.contextLength)} tokens</dd>
          </div>{/if}
        {#if validTokenLimit(model.metadata?.maxOutputTokens)}<div>
            <dt>Maximum output</dt>
            <dd>{tokenLimit(model.metadata.maxOutputTokens)} tokens</dd>
          </div>{/if}
        {#if inputs.length}<div>
            <dt>Provider input</dt>
            <dd>{inputs.join(', ')}</dd>
          </div>{/if}
        {#if toolCapability(model) !== null}<div>
            <dt>Tool calling</dt>
            <dd>{capability(toolCapability(model))}</dd>
          </div>{/if}
        {#if reasoningCapability(model) !== null}<div>
            <dt>Reasoning</dt>
            <dd>{capability(reasoningCapability(model))}</dd>
          </div>{/if}
      </dl>
      {#if missingFacts.length}<p class="hint">Not reported: {missingFacts.join(', ')}.</p>{/if}
      <p class="hint">
        ChatWright uses text responses and compatible image/PDF inputs. Local tools require model
        support.
      </p>
      {#if validTokenLimit(model.contextLength) || validTokenLimit(model.metadata?.maxOutputTokens)}<p
          class="hint"
        >
          Input and output share the context window; the output limit is a ceiling.
        </p>{/if}
    </section>
    <section class="model-spec-section" aria-label="Token pricing">
      <div class="model-section-heading">
        <h4>Token pricing</h4>
        <span>USD per million tokens</span>
      </div>
      <dl class="model-price-grid">
        <div>
          <dt>Input</dt>
          <dd>{rate(tokenPrice(model, 'input'))}</dd>
        </div>
        <div>
          <dt>Output</dt>
          <dd>{rate(tokenPrice(model, 'output'))}</dd>
        </div>
      </dl>
      {#if conditionalPricing(model)}<p class="model-pricing-notice">
          Conditional pricing applies. See pricing rules below.
        </p>{/if}
      <p class="hint">
        Published catalogue rates, not a request quote. Actual charges can vary by route, caching
        and additional fees.
      </p>
    </section>
  </div>
{/if}
<details class="picker-details" class:expanded-details={expanded}>
  <summary>{expanded ? 'Technical details and sources' : `Model details · ${model.name}`}</summary>
  {#if !expanded}
    <p>{inputDescription(model)}</p>
    <dl class="model-fact-grid">
      <div>
        <dt>Provider route</dt>
        <dd>{providerName(model.providerId)}</dd>
      </div>
      <div>
        <dt>Context window</dt>
        <dd>{tokenLimit(model.contextLength)} tokens</dd>
      </div>
      <div>
        <dt>Maximum output</dt>
        <dd>{tokenLimit(model.metadata?.maxOutputTokens)} tokens</dd>
      </div>
      <div>
        <dt>Tool calling</dt>
        <dd>{capability(toolCapability(model))}</dd>
      </div>
      <div>
        <dt>Reasoning</dt>
        <dd>{capability(reasoningCapability(model))}</dd>
      </div>
    </dl>
    <p>{modelPrices(model).join(' · ') || 'Pricing unavailable'}</p>
    {#if conditionalPricing(model)}<p>Conditional pricing applies.</p>{/if}
  {/if}
  <dl class="model-fact-grid">
    <div>
      <dt>Model ID</dt>
      <dd><code>{model.id}</code></dd>
    </div>
    {#if expanded}<div>
        <dt>Provider route</dt>
        <dd>{providerName(model.providerId)}</dd>
      </div>{/if}
    {#if modelAuthor(model)}<div>
        <dt>{model.providerId === 'openrouter' ? 'Model namespace' : 'Developer'}</dt>
        <dd>{modelAuthor(model)}{model.providerId === 'openrouter' ? ' (from model ID)' : ''}</dd>
      </div>{/if}
    {#if model.metadata?.canonicalSlug}<div>
        <dt>Canonical ID</dt>
        <dd>{model.metadata.canonicalSlug}</dd>
      </div>{/if}
    {#if outputs.length}<div>
        <dt>Provider output</dt>
        <dd>{outputs.join(', ')}</dd>
      </div>{/if}
    {#each [['Added to catalogue', model.metadata?.created], ['Knowledge cutoff', model.metadata?.knowledgeCutoff], ['Expiration date', model.metadata?.expirationDate]] as [label, date]}
      {#if date && catalogueDate(date) !== 'Unknown'}<div>
          <dt>{label}</dt>
          <dd>{catalogueDate(date)}</dd>
        </div>{/if}
    {/each}
  </dl>
  {#if model.providerId === 'openrouter'}<p class="hint">
      The namespace identifies the model family in OpenRouter; it does not identify the endpoint
      serving a request. Capabilities and descriptions are provider-reported.
    </p>{:else}<p class="hint">
      Capabilities and pricing come from ChatWright’s documented OpenAI Direct registry, not the
      Models API.
    </p>{/if}
  <p class="hint">
    Provider modalities do not enable audio, video or image generation in ChatWright. Output is
    limited by the context remaining after input.
  </p>
  <p>Supported parameters: {model.supportedParameters.join(', ') || 'Not reported'}</p>
  {#if efforts.length}<p>Reasoning efforts: {efforts.join(', ')}</p>{/if}
  {#if expanded}
    <h4>Pricing rules and additional fees</h4>
    <p>{modelPrices(model).join(' · ') || 'Token pricing unavailable'}</p>
    {#if otherRates.length}<dl class="model-fact-grid">
        {#each otherRates as [key, value]}<div>
            <dt>{key}</dt>
            <dd>
              {rate(
                value,
                key === 'request'
                  ? 'request'
                  : key === 'image'
                    ? 'image'
                    : key === 'web_search'
                      ? 'search'
                      : ['internal_reasoning', 'input_cache_write_1h'].includes(key)
                        ? 'token'
                        : 'provider unit (unspecified)',
              )}
            </dd>
          </div>{/each}
      </dl>{/if}
    {#if longContext}<p class="hint">
        Above {validTokenLimit(longContext.threshold)
          ? longContext.threshold.toLocaleString('en-GB')
          : 'an unreported number of'} input tokens: {rate(longContext.input)}/M input · {rate(
          longContext.output,
        )}/M output{longContext.cachedInput !== undefined
          ? ` · ${rate(longContext.cachedInput)}/M cached input`
          : ''}{longContext.cacheWrite !== undefined
          ? ` · ${rate(longContext.cacheWrite)}/M cache write`
          : ''}.
      </p>{/if}
    {#if model.metadata?.pricingRulesUnknown || (pricing?.overrides !== undefined && !Array.isArray(pricing.overrides))}<p
        class="hint"
      >
        Some provider pricing rules are unknown or malformed. Pricing is incomplete.
      </p>{/if}
    {#if pricingRules.length}
      <div class="pricing-rules">
        <h4>Conditional pricing</h4>
        <p class="hint">
          Provider rules use USD per token/request/unit. All conditions in a rule must match; later
          rules override earlier values per price field. Unknown conditions are retained for
          inspection.
        </p>
        {#each pricingRules as rule, index}<details>
            <summary>Rule {index + 1}</summary>
            <pre>{JSON.stringify(rule, null, 2)}</pre>
          </details>{/each}
      </div>
    {/if}
    <p class="hint">
      Additional request, input and search charges may apply. Unreported charges are not zero.
    </p>
  {/if}
  <dl class="model-fact-grid model-provenance">
    <div>
      <dt>Source</dt>
      <dd>
        {model.metadata?.provenance?.kind ?? 'Not reported'} · {model.metadata?.provenance
          ?.confidence ?? 'unverified'}
      </dd>
    </div>
    <div>
      <dt>Catalogue fetched</dt>
      <dd>{catalogueTimestamp(model.fetchedAt)}</dd>
    </div>
    {#if model.metadata?.provenance?.verifiedAt}<div>
        <dt>Documentation verified</dt>
        <dd>{catalogueDate(model.metadata.provenance.verifiedAt)}</dd>
      </div>{/if}
    {#if model.metadata?.provenance?.sourceUrl}<div>
        <dt>Source URL</dt>
        <dd>{model.metadata.provenance.sourceUrl}</dd>
      </div>{/if}
  </dl>
  {#if model.metadata?.catalogueCredentialChanged}<p class="hint">
      Cached under a previous provider configuration. Refresh to update. Model access remains
      subject to provider authorisation.
    </p>{/if}
</details>
