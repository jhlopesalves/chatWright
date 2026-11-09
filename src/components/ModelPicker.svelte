<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  import ModelDetails from './ModelDetails.svelte';
  import { compatibilityError } from '../lib/attachments';
  import type { Attachment } from '../lib/types';
  import { providerName, type Model, type ProviderId } from '../lib/types';
  import { catalogueGroups, reasoningCapability, toolCapability } from '../lib/model-catalogue';
  import { modelPreferences, modelKey } from '../lib/model-preferences';
  import { modelPrices, tokenLimit } from '../lib/model-catalogue';
  import { supportsWeb } from '../lib/web';
  import type { WebMode } from '../lib/types';
  export let models: Model[];
  export let configuredProviders: ProviderId[] = ['openrouter', 'openai'];
  export let disabled = false;
  export let requiredInput: Pick<Attachment, 'kind' | 'originalName'>[] = [];
  export let webMode: WebMode = 'off';
  export let modelId: string;
  export let providerId: ProviderId;
  export let onSelect: (
    providerId: ProviderId,
    id: string,
  ) => void | boolean | Promise<void | boolean>;
  export let onSettings: (() => void) | undefined = undefined;
  export let onExplore: (() => void) | undefined = undefined;
  export let onConfigureProviders: (() => void) | undefined = undefined;
  const pickerId = `model-picker-${crypto.randomUUID()}`;
  let query = '';
  let detail: Model | undefined;
  $: favouriteModels = query.trim()
    ? []
    : $modelPreferences.favourites.flatMap((key) =>
        models.filter((model) => modelKey(model) === key),
      );
  $: recentModels = query.trim()
    ? []
    : $modelPreferences.recent.flatMap((key) =>
        models.filter((model) => modelKey(model) === key && !favouriteModels.includes(model)),
      );
  let open = false;
  $: if (disabled) open = false;
  let showUnverified = false;
  let picker: HTMLDivElement;
  let trigger: HTMLButtonElement;
  let searchInput: HTMLInputElement;
  $: selected = models.find((m) => m.providerId === providerId && m.id === modelId);
  // OpenRouter catalogue names commonly prefix the human name with the vendor.
  // Keep the full catalogue name and route in the picker and trigger tooltip.
  $: displayName = selected
    ? selected.providerId === 'openrouter'
      ? selected.name.replace(/^[^:]+:\s+/, '')
      : selected.name
    : modelId || 'Choose a model';
  $: groups = catalogueGroups(models, query);
  $: knownDirect = groups.knownDirect;
  $: openRouter = groups.openRouter;
  $: unverifiedDirect = groups.unverifiedDirect;
  $: available = [
    ...(providerId === 'openrouter' ? openRouter : knownDirect),
    ...(providerId === 'openrouter' ? knownDirect : openRouter),
    ...(query.trim() || showUnverified ? unverifiedDirect : []),
  ];
  $: filtered = [
    ...favouriteModels,
    ...recentModels,
    ...available.filter(
      (model) => !recentModels.includes(model) && !favouriteModels.includes(model),
    ),
  ].slice(0, 80);
  export async function show() {
    if (disabled) return;
    open = true;
    query = '';
    showUnverified = false;
    detail = selected;
    await tick();
    searchInput?.focus();
  }
  async function toggle() {
    if (disabled) return;
    open = !open;
    query = '';
    showUnverified = false;
    if (open) {
      detail = selected;
      await tick();
      searchInput?.focus();
    }
  }
  function close(restoreFocus = false) {
    open = false;
    if (restoreFocus) trigger?.focus();
  }
  async function select(model: Model) {
    if (disabled || !configuredProviders.includes(model.providerId)) return;
    const result = onSelect(model.providerId, model.id);
    close(true);
    if ((await result) !== false) modelPreferences.remember(model);
  }
  function keydown(event: KeyboardEvent) {
    if (!open || event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (event.key === 'Enter' && event.target === searchInput && filtered[0]) {
      event.preventDefault();
      select(filtered[0]);
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const buttons = [
        ...picker.querySelectorAll<HTMLButtonElement>('.model-results .model-choice'),
      ];
      if (!buttons.length) return;
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      const next =
        event.key === 'ArrowDown'
          ? index < 0
            ? 0
            : (index + 1) % buttons.length
          : index < 0
            ? buttons.length - 1
            : (index - 1 + buttons.length) % buttons.length;
      buttons[next].focus();
    }
  }
  function focusout(event: FocusEvent) {
    // WebKit can briefly report no active element during a pointer transition.
    // A null relatedTarget is inconclusive; the window pointer handler handles
    // outside clicks without removing a result before its click event arrives.
    if (
      open &&
      event.relatedTarget &&
      (!(event.relatedTarget instanceof Node) || !picker?.contains(event.relatedTarget))
    )
      close();
  }
  function outside(event: PointerEvent) {
    if (open && !picker?.contains(event.target as Node)) close();
  }
  /** Keep the catalogue inside its conversation pane and the visible viewport. */
  function placePopover(node: HTMLDivElement) {
    function place() {
      const anchor = trigger.getBoundingClientRect();
      const pane = trigger.closest('.chat-area')?.getBoundingClientRect();
      const left = Math.max(8, (pane?.left ?? 0) + 8);
      const right = Math.min(window.innerWidth - 8, (pane?.right ?? window.innerWidth) - 8);
      const width = Math.min(520, Math.max(0, right - left));
      node.style.width = `${width}px`;
      node.style.left = `${Math.max(left, Math.min(anchor.left, right - width))}px`;
      const below = window.innerHeight - anchor.bottom - 12;
      const above = anchor.top - 12;
      const upwards = below < 260 && above > below;
      node.style.maxHeight = `${Math.max(0, Math.min(650, upwards ? above : below))}px`;
      node.style.top = `${upwards ? anchor.top - node.offsetHeight - 4 : anchor.bottom + 4}px`;
    }
    place();
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    return {
      destroy() {
        window.removeEventListener('resize', place);
        window.removeEventListener('scroll', place, true);
      },
    };
  }
</script>

<svelte:window onpointerdown={outside} />
<div class="model-picker" bind:this={picker} onfocusout={focusout}>
  <button
    bind:this={trigger}
    class="model-trigger"
    type="button"
    {disabled}
    onclick={toggle}
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={`Choose model: ${displayName}`}
    title={`${selected?.name ?? modelId} · ${providerName(providerId)} · ${modelId}${selected?.providerId === 'openai' && selected.responsesCompatible !== true ? ' · compatibility unverified' : ''}`}
  >
    <span>{displayName}</span>
    <Icon name="down" size={14} />
  </button>
  {#if open}
    <div
      class="model-popover"
      role="dialog"
      aria-label="Choose a model"
      onkeydown={keydown}
      tabindex="-1"
      use:placePopover
    >
      <input
        bind:this={searchInput}
        aria-label="Search models"
        placeholder="Search models or IDs"
        bind:value={query}
      />
      <p class="model-count">
        {available.length > filtered.length
          ? `Showing ${filtered.length} of ${available.length}; refine your search`
          : `${available.length} displayed models`}
      </p>
      {#if !query.trim() && unverifiedDirect.length}<button
          class="secondary unverified-toggle"
          type="button"
          onclick={() => (showUnverified = !showUnverified)}
          >{showUnverified ? 'Hide' : 'Show'}
          {unverifiedDirect.length} unverified OpenAI Direct models</button
        >{/if}
      <div class="model-results">
        {#each filtered as model, index (`${model.providerId}:${model.id}`)}
          {#if index === 0 && favouriteModels.length}<h3>Favourites</h3>
          {:else if index === favouriteModels.length && recentModels.length}<h3>Recently used</h3>
          {:else if index === favouriteModels.length + recentModels.length || (index > favouriteModels.length + recentModels.length && filtered[index - 1]?.providerId !== model.providerId)}<h3
            >
              {providerName(model.providerId)}
            </h3>{/if}
          <div class="quick-model-row">
            <button
              type="button"
              class="model-choice"
              aria-disabled={!configuredProviders.includes(model.providerId)}
              class:chosen={model.providerId === providerId && model.id === modelId}
              aria-pressed={model.providerId === providerId && model.id === modelId}
              onclick={() => select(model)}
              onfocus={() => (detail = model)}
              onpointerenter={() => (detail = model)}
            >
              <div class="model-row-heading">
                <strong id={`${pickerId}-${index}`}>{model.name}</strong>{' '}<span
                  >{providerName(model.providerId)}</span
                >
              </div>
              <div class="model-row-facts">
                <small
                  >{model.contextLength
                    ? tokenLimit(model.contextLength)
                    : 'Context unknown'}{model.metadata?.inputModalities?.includes('image')
                    ? ' · Image'
                    : ''}{model.metadata?.inputModalities?.includes('file')
                    ? ' · PDF'
                    : ''}{toolCapability(model) ? ' · Tools' : ''}{reasoningCapability(model)
                    ? ' · Reasoning'
                    : ''}{supportsWeb(model) ? ' · Web' : ''}</small
                ><small class="model-row-price"
                  >{modelPrices(model)
                    .filter((price) => / (input|output)$/.test(price))
                    .join(' / ') || 'Pricing unverified'}</small
                >
              </div>
              {#if model.providerId === 'openai' && model.responsesCompatible !== true}<small
                  class="unknown">Compatibility/pricing unverified</small
                >{/if}
              {#if !configuredProviders.includes(model.providerId)}<small class="unknown"
                  >Provider not configured · configure {providerName(model.providerId)} in Settings</small
                >{/if}
              {#if compatibilityError(model, requiredInput)}<small class="unknown"
                  >Incompatible with this conversation’s attachments</small
                >{/if}
              {#if webMode === 'auto' && !supportsWeb(model)}<small class="unknown"
                  >Web unavailable for this model/route</small
                >{/if}
            </button>
            <button
              type="button"
              class="quick-favourite"
              aria-label={$modelPreferences.favourites.includes(modelKey(model))
                ? 'Remove favourite'
                : 'Favourite model'}
              aria-describedby={`${pickerId}-${index}`}
              aria-pressed={$modelPreferences.favourites.includes(modelKey(model))}
              onclick={() => modelPreferences.toggleFavourite(model)}
              title="Toggle favourite"><Icon name="star" size={16} /></button
            >
          </div>
        {:else}
          <p class="muted pad">No matching cached models.</p>
        {/each}
      </div>
      {#if detail}<ModelDetails model={detail} />{/if}
      {#if onSettings || onExplore || onConfigureProviders}
        <div class="model-picker-footer">
          {#if onConfigureProviders && configuredProviders.length < 2}<button
              class="ghost model-settings-action"
              type="button"
              onclick={() => {
                close(true);
                onConfigureProviders?.();
              }}><Icon name="settings" />Configure providers</button
            >{/if}
          {#if onExplore}<button
              class="ghost model-settings-action explore-action"
              type="button"
              onclick={() => {
                close(true);
                onExplore?.();
              }}><Icon name="search" />Explore models<Icon name="forward" size={14} /></button
            >{/if}
          {#if onSettings}
            <button
              class="ghost model-settings-action"
              type="button"
              onclick={() => {
                close(true);
                onSettings?.();
              }}><Icon name="settings" />Model settings</button
            >
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>
