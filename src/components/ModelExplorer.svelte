<script lang="ts">
  import { tick } from 'svelte';
  import Dialog from './Dialog.svelte';
  import Icon from './Icon.svelte';
  import ModelDetails from './ModelDetails.svelte';
  import type { Attachment, Model, ProviderId, RequestMode, WebMode } from '../lib/types';
  import { providerName } from '../lib/types';
  import {
    catalogueStale,
    exploreModels,
    freeTokenPricing,
    modelAuthor,
    modelModalities,
    tokenPriceSummary,
    reasoningCapability,
    tokenLimit,
    toolCapability,
    textConversationModel,
    validTokenLimit,
    type ModelSort,
  } from '../lib/model-catalogue';
  import { modelKey, modelPreferences } from '../lib/model-preferences';
  import { compatibilityError } from '../lib/attachments';
  import { webCompatibilityError } from '../lib/web';
  import { modeCompatibilityError } from '../lib/request-modes';

  export let models: Model[];
  export let configuredProviders: ProviderId[] = ['openrouter', 'openai'];
  export let refreshingProviders: ProviderId[] = [];
  export let refreshErrors: Partial<Record<ProviderId, string>> = {};
  export let currentAvailable = false;
  export let currentBusy = false;
  export let currentLoading = false;
  export let currentKey = '';
  export let requiredInput: Pick<Attachment, 'kind' | 'originalName'>[] = [];
  export let webMode: WebMode = 'off';
  export let modes: RequestMode[] = [];
  export let onClose: () => void;
  export let onUse: (model: Model) => void;
  export let onNewChat: (model: Model) => void;
  export let onSettings: () => void;
  export let onRefresh: (provider: ProviderId) => Promise<void>;

  let narrowFilters = window.innerWidth <= 700;
  let filtersOpen = !narrowFilters;
  let query = '';
  let provider = '';
  let input = '';
  let tools = false;
  let reasoning = false;
  let free = false;
  let sort: ModelSort = 'name';
  let collection: 'all' | 'favourites' | 'recent' = 'all';
  // Seed once from the conversation. Browsing never writes back to its route.
  let inspectedKey = currentKey;
  let detailVisible = false;
  let descriptionExpanded = false;
  let limit = 60;
  let localRefreshErrors: Partial<Record<ProviderId, string>> = {};
  let localRefreshing: ProviderId[] = [];
  let inspectionTrigger: HTMLButtonElement | null = null;
  let detailHeading: HTMLHeadingElement;
  let resultsHeading: HTMLHeadingElement;
  $: matched = exploreModels(models, { query, provider, input, tools, reasoning, free, sort });
  $: keys = collection === 'favourites' ? $modelPreferences.favourites : $modelPreferences.recent;
  $: results =
    collection === 'all'
      ? matched
      : collection === 'recent'
        ? keys.flatMap((key) => matched.filter((model) => modelKey(model) === key))
        : matched.filter((model) => keys.includes(modelKey(model)));
  $: (query, provider, input, tools, reasoning, free, sort, collection, (limit = 60));
  $: inspected = models.find(
    (model) => modelKey(model) === inspectedKey && textConversationModel(model),
  );
  $: description =
    typeof inspected?.metadata?.description === 'string'
      ? inspected.metadata.description.trim()
      : '';
  $: descriptionLong = description.length > 320;
  $: descriptionPreview = descriptionLong
    ? `${description.slice(0, 320).replace(/\s+\S*$/, '')}…`
    : description;
  $: (inspectedKey, (descriptionExpanded = false));
  $: filteredOut = inspected && !results.some((model) => modelKey(model) === inspectedKey);
  $: refreshing = refreshingProviders.length > 0 || localRefreshing.length > 0;
  $: unavailable = inspected && !configuredProviders.includes(inspected.providerId);
  $: useError = !currentAvailable
    ? 'Open a conversation to use this model here.'
    : currentBusy
      ? 'Wait for this conversation to finish generating.'
      : currentLoading
        ? 'Wait for this conversation’s history to load.'
        : unavailable
          ? 'Configure this provider in Settings first.'
          : inspected
            ? compatibilityError(inspected, requiredInput) ||
              webCompatibilityError(inspected, webMode) ||
              modeCompatibilityError(inspected, modes)
            : null;
  $: stale = catalogueStale(models);
  function resetFilters() {
    query = '';
    provider = '';
    input = '';
    tools = false;
    reasoning = false;
    free = false;
    collection = 'all';
    sort = 'name';
  }
  async function inspect(model: Model, trigger: HTMLButtonElement) {
    inspectionTrigger = trigger;
    inspectedKey = modelKey(model);
    detailVisible = true;
    await tick();
    detailHeading?.focus();
  }
  async function back() {
    detailVisible = false;
    await tick();
    if (inspectionTrigger?.isConnected) inspectionTrigger.focus();
    else resultsHeading?.focus();
  }
  async function refresh(provider: ProviderId) {
    localRefreshErrors = { ...localRefreshErrors, [provider]: '' };
    localRefreshing = [...localRefreshing, provider];
    try {
      await onRefresh(provider);
    } catch (error) {
      localRefreshErrors = {
        ...localRefreshErrors,
        [provider]: error instanceof Error ? error.message : String(error),
      };
    } finally {
      localRefreshing = localRefreshing.filter((id) => id !== provider);
    }
  }
</script>

<svelte:window
  onresize={() => {
    const narrow = window.innerWidth <= 700;
    if (narrow !== narrowFilters) {
      narrowFilters = narrow;
      filtersOpen = !narrow;
    }
  }}
/>
<Dialog title="Model Explorer" explorerLayout {onClose} showFooter={false}>
  <div class="model-explorer" class:show-detail={detailVisible}>
    <div class="explorer-browse">
      <div class="explorer-intro">
        <h3>Find a model</h3>
        <p class="hint">Explore capabilities and prices, and keep your favourites close.</p>
      </div>
      <label class="explorer-search"
        ><span class="sr-only">Search model catalogue</span><Icon name="search" /><input
          type="search"
          bind:value={query}
          placeholder="Search names, authors, IDs or descriptions"
        /></label
      >
      <div class="explorer-collections" role="group" aria-label="Model collection">
        <button
          class:active={collection === 'all'}
          aria-pressed={collection === 'all'}
          onclick={() => (collection = 'all')}>All models</button
        >
        <button
          class:active={collection === 'favourites'}
          aria-pressed={collection === 'favourites'}
          onclick={() => (collection = 'favourites')}
          >Favourites <span>{$modelPreferences.favourites.length}</span></button
        >
        <button
          class:active={collection === 'recent'}
          aria-pressed={collection === 'recent'}
          onclick={() => (collection = 'recent')}>Recently used</button
        >
      </div>
      <details
        class="explorer-filter-panel"
        open={filtersOpen}
        ontoggle={(event) => (filtersOpen = event.currentTarget.open)}
      >
        <summary
          >Filters and sorting{#if provider || input || tools || reasoning || free}<span
              >Filters active</span
            >{/if}</summary
        >
        <div class="explorer-filters">
          <label
            >Provider<select bind:value={provider}
              ><option value="">All providers</option><option value="openrouter">OpenRouter</option
              ><option value="openai">OpenAI Direct</option></select
            ></label
          >
          <label
            >Provider input<select bind:value={input}
              ><option value="">Any input</option><option value="text">Text</option><option
                value="image">Image</option
              ><option value="file">PDF / file</option></select
            ></label
          >
          <label
            >Sort by<select bind:value={sort}
              ><option value="name">Name A–Z</option><option value="context">Largest context</option
              ><option value="input">Lowest input price</option><option value="output"
                >Lowest output price</option
              ><option value="newest">Newest added</option></select
            ></label
          >
        </div>
        <div class="explorer-toggles" role="group" aria-label="Capabilities and pricing">
          <label><input type="checkbox" bind:checked={tools} />Tool calling</label><label
            ><input type="checkbox" bind:checked={reasoning} />Reasoning</label
          ><label><input type="checkbox" bind:checked={free} />Free tokens</label>
        </div>
      </details>
      <details
        class="explorer-catalogue-panel"
        open={!narrowFilters ||
          Object.values(refreshErrors).some(Boolean) ||
          Object.values(localRefreshErrors).some(Boolean)}
      >
        <summary
          >Catalogue <span
            >{refreshing
              ? 'Refreshing…'
              : stale
                ? 'Refresh available'
                : !models.length
                  ? 'Not cached yet'
                  : 'Cached locally'}</span
          ></summary
        >
        <div class="explorer-catalogue-status" aria-live="polite">
          {#if refreshing}<p role="status">
              Refreshing catalogue… Cached models remain available.
            </p>{:else if stale}<p>
              Cached catalogue may be out of date. Refresh for current metadata.
            </p>{/if}
          {#each ['openrouter', 'openai'] as providerId}
            {@const pending =
              refreshingProviders.includes(providerId as ProviderId) ||
              localRefreshing.includes(providerId as ProviderId)}
            {@const failure =
              refreshErrors[providerId as ProviderId] ||
              localRefreshErrors[providerId as ProviderId]}
            <div>
              <span
                >{providerName(providerId)}{!configuredProviders.includes(providerId as ProviderId)
                  ? ' · not configured'
                  : ''}</span
              ><button
                class="ghost"
                disabled={pending || !configuredProviders.includes(providerId as ProviderId)}
                onclick={() => refresh(providerId as ProviderId)}
                aria-label={`Refresh ${providerName(providerId)} models`}
                >{pending ? 'Refreshing…' : failure ? 'Retry' : 'Refresh'}</button
              >
            </div>
            {#if failure}<p class="error" role="alert">{failure}</p>{/if}
          {/each}
        </div>
      </details>
      {#if configuredProviders.length < 2}<button
          class="ghost explorer-configure"
          onclick={onSettings}><Icon name="settings" size={16} />Configure providers</button
        >{/if}
      <div class="explorer-result-heading">
        <h3 tabindex="-1" bind:this={resultsHeading}>
          {results.length}
          {results.length === 1 ? 'model' : 'models'}
        </h3>
        <button class="ghost" onclick={resetFilters}>Reset filters</button>
      </div>
      <div class="explorer-results" aria-label="Model results" aria-busy={refreshing}>
        {#each results.slice(0, limit) as model (modelKey(model))}
          <article
            class="explorer-card"
            class:inspected={inspected && modelKey(inspected) === modelKey(model)}
          >
            <div class="explorer-card-top">
              <button
                class="explorer-model-name"
                onclick={(event) => inspect(model, event.currentTarget)}
                aria-label={`Inspect ${model.name}`}
                aria-pressed={!!inspected && modelKey(inspected) === modelKey(model)}
                ><strong>{model.name}</strong><span
                  >{providerName(model.providerId)}{modelAuthor(model)
                    ? ` · ${modelAuthor(model)}`
                    : ''}</span
                ></button
              ><button
                class="icon-button favourite-action"
                aria-label={`${$modelPreferences.favourites.includes(modelKey(model)) ? 'Remove favourite' : 'Favourite'} ${model.name}`}
                aria-pressed={$modelPreferences.favourites.includes(modelKey(model))}
                onclick={() => modelPreferences.toggleFavourite(model)}><Icon name="star" /></button
              >
            </div>
            {#if model.metadata?.description}<p class="explorer-card-description">
                {model.metadata.description}
              </p>{/if}
            <div class="explorer-card-facts">
              {#if validTokenLimit(model.contextLength)}<span
                  >{tokenLimit(model.contextLength)} context</span
                >{/if}{#if modelModalities(model, 'input').includes('image')}<span>Image input</span
                >{/if}{#if toolCapability(model) === true}<span>Tools</span
                >{/if}{#if reasoningCapability(model) === true}<span>Reasoning</span
                >{/if}{#if freeTokenPricing(model)}<span>Free tokens</span>{/if}
            </div>
            <p class="explorer-card-price">
              {tokenPriceSummary(model)}
            </p>
          </article>
        {:else}<div class="explorer-empty">
            <Icon name="search" size={28} />
            <h3>
              {!models.length
                ? 'No cached models yet'
                : collection === 'favourites'
                  ? 'No matching favourites'
                  : collection === 'recent'
                    ? 'No recently used models match'
                    : 'No models match these filters'}
            </h3>
            <p>
              {!models.length
                ? 'Configure a provider and refresh its catalogue to browse models.'
                : 'Adjust your filters or search to see more models.'}
            </p>
            {#if !models.length && configuredProviders.length === 0}<button
                class="secondary"
                onclick={onSettings}>Open provider settings</button
              >{:else if !models.length}<button
                class="secondary"
                disabled={refreshing}
                onclick={() => Promise.allSettled(configuredProviders.map(refresh))}
                >Refresh catalogue</button
              >{:else}<button class="secondary" onclick={resetFilters}>Reset filters</button>{/if}
          </div>{/each}
        {#if results.length > limit}<button
            class="secondary explorer-more"
            onclick={() => (limit += 60)}
            >Show more models ({results.length - limit} remaining)</button
          >{/if}
      </div>
      <p class="explorer-footnote">
        Text conversation models only. OpenAI Direct requires documented Responses compatibility.
        Filters require known metadata; unknown prices and capabilities are not treated as free or
        supported.
      </p>
    </div>
    <section class="explorer-detail" aria-label="Model inspection">
      <button class="ghost explorer-back" onclick={back}
        ><Icon name="back" size={16} />Back to models</button
      >
      {#if inspected}
        <div class="explorer-detail-title">
          <p class="explorer-eyebrow">
            {modelAuthor(inspected) ? `${modelAuthor(inspected)} · ` : ''}{providerName(
              inspected.providerId,
            )}
          </p>
          <h3 bind:this={detailHeading} tabindex="-1">{inspected.name}</h3>
          <p class="model-description">
            {(descriptionExpanded ? description : descriptionPreview) ||
              'No description supplied by this catalogue.'}
          </p>
          {#if descriptionLong}<button
              class="ghost explorer-description-toggle"
              aria-expanded={descriptionExpanded}
              onclick={() => (descriptionExpanded = !descriptionExpanded)}
              >{descriptionExpanded ? 'Show less' : 'Read full description'}</button
            >{/if}
        </div>
        {#if filteredOut}<p class="explorer-inspection-note" role="status">
            This model is outside the current results. Its profile remains open.
          </p>{/if}
        <div class="explorer-selection">
          <button
            class="primary"
            disabled={!!useError || currentKey === modelKey(inspected)}
            onclick={() => onUse(inspected!)}
            >{currentKey === modelKey(inspected)
              ? 'Current model'
              : 'Use in this conversation'}</button
          >
          <button class="secondary" disabled={unavailable} onclick={() => onNewChat(inspected!)}
            >Start new chat</button
          >
          <button
            class="ghost favourite-detail"
            aria-pressed={$modelPreferences.favourites.includes(modelKey(inspected))}
            onclick={() => modelPreferences.toggleFavourite(inspected!)}
            ><Icon name="star" size={16} />{$modelPreferences.favourites.includes(
              modelKey(inspected),
            )
              ? 'Remove favourite'
              : 'Add to favourites'}</button
          >
          {#if useError}<p class="hint">{useError}</p>{/if}
          {#if unavailable}<p class="hint">
              Configure {providerName(inspected.providerId)} in Settings to start a chat.
            </p>{/if}
        </div>
        {#key modelKey(inspected)}<ModelDetails
            model={inspected}
            expanded
            showDescription={false}
          />{/key}
      {:else}<div class="explorer-empty explorer-discovery">
          <Icon name="search" size={28} />
          <h3>{inspectedKey ? 'Model no longer in the catalogue' : 'Discover your next model'}</h3>
          <p>Select a model to inspect its capabilities, prices and source.</p>
        </div>{/if}
    </section>
  </div>
</Dialog>
