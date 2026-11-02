<script lang="ts">
  import type { GenerationSettings, Model } from '../lib/types';
  import { providerName } from '../lib/types';
  import { inputDescription } from '../lib/attachments';
  import { modelPrices, tokenLimit } from '../lib/model-catalogue';
  import { controlsForModel, normaliseSettings } from '../lib/generation-settings';
  import { supportsWeb } from '../lib/web';
  import Select from './Select.svelte';

  export let settings: GenerationSettings;
  export let model: Model | undefined;
  export let onChange: (settings: GenerationSettings) => void;

  const effortLabels: Record<string, string> = {
    none: 'None',
    minimal: 'Minimal',
    low: 'Low',
    medium: 'Medium',
    high: 'High',
    xhigh: 'Extra high',
    max: 'Maximum',
  };
  $: controls = controlsForModel(model);
  $: samplingAvailable = !controls.samplingRequiresNone || settings.reasoning?.effort === 'none';
  $: prices = model ? modelPrices(model) : [];
  $: availableControls = [
    controls.maxOutput ? 'Max output' : '',
    controls.reasoningEfforts?.length ? 'Reasoning effort' : '',
    controls.reasoningTokenBudget ? 'Reasoning token budget' : '',
    controls.temperature && samplingAvailable ? 'Temperature' : '',
    controls.topP && samplingAvailable ? 'Top-p' : '',
  ].filter(Boolean);
  function change(next: GenerationSettings) {
    onChange(normaliseSettings(next, model));
  }
  function numberSetting(key: 'temperature' | 'top_p' | 'max_completion_tokens', value: string) {
    const next = { ...settings };
    if (value === '') delete next[key];
    else Object.assign(next, { [key]: Number(value) });
    change(next);
  }
  function reasoning(key: 'effort' | 'max_tokens', value: string) {
    const next: GenerationSettings = { ...settings, reasoning: { ...settings.reasoning } };
    if (value === '') delete next.reasoning?.[key];
    else {
      Object.assign(next.reasoning!, { [key]: key === 'max_tokens' ? Number(value) : value });
      if (key === 'effort') delete next.reasoning?.max_tokens;
      else delete next.reasoning?.effort;
    }
    if (Object.keys(next.reasoning!).length === 0) delete next.reasoning;
    change(next);
  }
</script>

{#if model}
  <div class="generation-grid">
    {#if controls.temperature && samplingAvailable}
      <label
        >Temperature <span class="hint">{controls.temperature.min}–{controls.temperature.max}</span>
        <input
          type="number"
          min={controls.temperature.min}
          max={controls.temperature.max}
          step="0.1"
          value={settings.temperature ?? ''}
          oninput={(e) => numberSetting('temperature', e.currentTarget.value)}
          placeholder="Model default"
        /></label
      >
    {/if}
    {#if controls.topP && samplingAvailable}
      <label
        >Top-p <span class="hint">{controls.topP.min}–{controls.topP.max}</span>
        <input
          type="number"
          min={controls.topP.min}
          max={controls.topP.max}
          step="0.05"
          value={settings.top_p ?? ''}
          oninput={(e) => numberSetting('top_p', e.currentTarget.value)}
          placeholder="Model default"
        /></label
      >
    {/if}
    {#if controls.maxOutput}
      <label
        >Max output tokens<input
          type="number"
          min="1"
          max={model.metadata?.maxOutputTokens ?? undefined}
          step="1"
          value={settings.max_completion_tokens ?? ''}
          oninput={(e) => numberSetting('max_completion_tokens', e.currentTarget.value)}
          placeholder="Model default"
        /></label
      >
    {/if}
    {#if controls.reasoningEfforts?.length}
      <Select
        label="Reasoning effort"
        value={settings.reasoning?.effort ?? ''}
        options={[
          {
            value: '',
            label: `Model default${controls.defaultReasoningEffort ? ` (${controls.defaultReasoningEffort})` : ''}`,
          },
          ...controls.reasoningEfforts.map((effort) => ({
            value: effort,
            label: effortLabels[effort] ?? effort,
          })),
        ]}
        onChange={(value) => reasoning('effort', value)}
      />
    {/if}
    {#if controls.reasoningTokenBudget}
      <label
        >Reasoning token budget<input
          type="number"
          min="1"
          step="1"
          value={settings.reasoning?.max_tokens ?? ''}
          oninput={(e) => reasoning('max_tokens', e.currentTarget.value)}
          placeholder="Model default"
        /></label
      >
    {/if}
  </div>
  {#if controls.samplingRequiresNone && settings.reasoning?.effort !== 'none' && (controls.temperature || controls.topP)}
    <p class="hint">Sampling controls are available when reasoning effort is set to None.</p>
  {/if}
{/if}

{#if model}<p class="compact-model-summary">{model.name} · {providerName(model.providerId)}</p>{/if}

{#if model}
  <details class="model-info" aria-label="Selected model information">
    <summary>Model details</summary>
    <div class="model-info-heading">
      <strong>{model.name}</strong><span>{providerName(model.providerId)} · {model.id}</span>
    </div>
    <p class="hint">
      {inputDescription(model)}{model.providerId === 'openrouter'
        ? ' · PDF: native or free parsing'
        : ''}
    </p>
    <p class="hint">
      {supportsWeb(model) ? 'Web search supported.' : 'Web unavailable for this model/route.'}
    </p>
    {#if model.responsesCompatible !== true && model.providerId === 'openai'}
      <p class="hint">
        Compatibility and pricing unverified. The app will send only the model ID and standard chat
        input.
      </p>
    {:else}
      <div class="model-info-facts">
        {#if model.contextLength}<span
            >Context <strong>{tokenLimit(model.contextLength)}</strong></span
          >{/if}
        {#if model.metadata?.maxOutputTokens}<span
            >Max output <strong>{tokenLimit(model.metadata.maxOutputTokens)}</strong></span
          >{/if}
        {#if controls.reasoningEfforts?.length}<span
            >Reasoning <strong>{controls.reasoningEfforts.join(' · ')}</strong></span
          >{/if}
      </div>
      {#if prices.length}<p class="model-info-prices">{prices.join(' · ')}</p>{/if}
      {#if model.metadata?.pricing?.longContext}<p class="hint">
          Inputs above {tokenLimit(model.metadata.pricing.longContext.threshold)} use long-context rates
          for the full request.
        </p>{/if}
      <p class="model-info-source" title={model.metadata?.provenance?.sourceUrl ?? ''}>
        {model.providerId === 'openrouter'
          ? 'OpenRouter catalogue'
          : 'Official OpenAI documentation'}
        {#if model.metadata?.provenance?.verifiedAt}
          · verified {model.metadata.provenance.verifiedAt}{/if}
        {#if model.providerId === 'openrouter'}
          · fetched {new Date(
            model.metadata?.provenance?.fetchedAt ?? model.fetchedAt,
          ).toLocaleString()}{/if}
      </p>
      <div class="model-control-summary">
        <strong>Available controls</strong>
        <span>{availableControls.join(' · ') || 'No optional controls exposed'}</span>
      </div>
      {#if !controls.temperature && !controls.topP}
        <p class="hint">Sampling controls are not exposed by this model.</p>
      {/if}
      <p class="hint">
        {model.providerId === 'openrouter'
          ? 'Available controls come from current OpenRouter catalogue metadata, cached at the fetch time above.'
          : "Available controls come from Personal Chat's verified OpenAI metadata registry."}
      </p>
    {/if}
  </details>
{:else}
  <p class="hint">Refresh the model catalogue to inspect model settings.</p>
{/if}
