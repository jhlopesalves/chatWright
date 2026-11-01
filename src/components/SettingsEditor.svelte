<script lang="ts">
  import type {
    Model,
    ProviderId,
    Settings,
    OpenrouterSearchEngine,
    WebToolLimit,
  } from '../lib/types';
  import type { AppearancePreferences } from '../lib/appearance';
  import { defaultAppearance } from '../lib/appearance';
  import Dialog from './Dialog.svelte';
  export let settings: Settings;
  export let models: Model[] = [];
  export let appearance: AppearancePreferences = { ...defaultAppearance };
  export let onAppearanceChange: (value: AppearancePreferences) => boolean = () => true;
  export let onSave: (
    instructions: string,
    budget: number | null,
    openrouterKey: string | null,
    openaiKey: string | null,
    openrouterSearchEngine: OpenrouterSearchEngine,
    maxWebToolCalls: WebToolLimit,
  ) => Promise<void>;
  export let onClose: () => void;
  export let onRefresh: (providerId: ProviderId) => Promise<void>;
  export let onHistory: (archived: boolean) => void = () => {};
  export let onUsage: () => void = () => {};
  let dialog: Dialog;
  type Section = 'appearance' | 'providers' | 'web' | 'instructions' | 'history' | 'budget';
  let section: Section =
    settings.hasOpenrouterKey || settings.hasOpenaiKey ? 'appearance' : 'providers';
  const sections: { id: Section; label: string }[] = [
    { id: 'appearance', label: 'Appearance' },
    { id: 'providers', label: 'Providers' },
    { id: 'web', label: 'Web' },
    { id: 'instructions', label: 'Instructions' },
    { id: 'history', label: 'Data & history' },
    { id: 'budget', label: 'Usage & budget' },
  ];
  let instructions = settings.personalInstructions;
  let budget = settings.monthlyBudget?.toString() ?? '';
  let searchEngine: OpenrouterSearchEngine = settings.openrouterSearchEngine ?? 'auto';
  let maxWebToolCalls: WebToolLimit = settings.maxWebToolCalls ?? 3;
  let keys: Record<ProviderId, string> = { openrouter: '', openai: '' };
  let removals: Record<ProviderId, boolean> = { openrouter: false, openai: false };
  let busy = false;
  let refreshing: ProviderId | null = null;
  let error = '';
  let appearanceSaved = true;
  $: providers = [
    { id: 'openrouter' as const, name: 'OpenRouter', configured: settings.hasOpenrouterKey },
    { id: 'openai' as const, name: 'OpenAI Direct', configured: settings.hasOpenaiKey },
  ];
  $: dirty =
    instructions !== settings.personalInstructions ||
    budget !== (settings.monthlyBudget?.toString() ?? '') ||
    searchEngine !== (settings.openrouterSearchEngine ?? 'auto') ||
    maxWebToolCalls !== (settings.maxWebToolCalls ?? 3) ||
    !!keys.openrouter ||
    !!keys.openai ||
    removals.openrouter ||
    removals.openai;

  function changeAppearance(next: AppearancePreferences) {
    appearance = next;
    appearanceSaved = onAppearanceChange(next);
  }
  function catalogueState(id: ProviderId) {
    const catalogue = models.filter((model) => model.providerId === id);
    const fetchedAt = catalogue
      .map((model) => model.fetchedAt)
      .sort()
      .at(-1);
    return catalogue.length
      ? `${catalogue.length.toLocaleString()} cached ${catalogue.length === 1 ? 'model' : 'models'}${fetchedAt ? ` · fetched ${new Date(fetchedAt).toLocaleString()}` : ''}`
      : 'No cached models. Refresh the catalogue after saving a key.';
  }
  async function submit() {
    error = '';
    const amount = budget === '' ? null : Number(budget);
    if (amount !== null && (!Number.isFinite(amount) || amount < 0)) {
      error = 'Monthly budget must be a non-negative number.';
      section = 'budget';
      return;
    }
    busy = true;
    try {
      await onSave(
        instructions,
        amount,
        removals.openrouter ? '' : keys.openrouter.trim() || null,
        removals.openai ? '' : keys.openai.trim() || null,
        searchEngine,
        maxWebToolCalls,
      );
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  async function refresh(providerId: ProviderId) {
    error = '';
    refreshing = providerId;
    try {
      await onRefresh(providerId);
    } catch (e) {
      error = String(e);
    } finally {
      refreshing = null;
    }
  }
</script>

<Dialog bind:this={dialog} title="Settings" {dirty} wide initialFocus="dialog" {onClose}>
  <div class="settings-layout">
    <nav class="settings-nav" aria-label="Settings sections">
      {#each sections as item}<button
          type="button"
          aria-pressed={section === item.id}
          onclick={() => (section = item.id)}>{item.label}</button
        >{/each}
    </nav>
    <section
      class="settings-content"
      aria-label={sections.find((item) => item.id === section)?.label}
    >
      {#if section === 'appearance'}
        <div class="settings-intro">
          <h3>Appearance</h3>
          <p class="hint">Applied immediately and saved on this device.</p>
        </div>
        <div class="settings-field">
          <label
            >Theme<select
              value={appearance.theme}
              aria-describedby="theme-help"
              onchange={(e) =>
                changeAppearance({
                  ...appearance,
                  theme: e.currentTarget.value as AppearancePreferences['theme'],
                })}
            >
              <option value="system">System</option><option value="light">Light</option><option
                value="dark">Dark</option
              >
            </select></label
          >
          <p class="hint" id="theme-help">System follows your device's light or dark appearance.</p>
        </div>
        <div class="settings-field">
          <label
            >Chat text size<select
              value={appearance.textSize}
              aria-describedby="text-size-help"
              onchange={(e) =>
                changeAppearance({
                  ...appearance,
                  textSize: e.currentTarget.value as AppearancePreferences['textSize'],
                })}
            >
              <option value="small">Small</option><option value="default">Default</option><option
                value="large">Large</option
              >
            </select></label
          >
          <p class="hint" id="text-size-help">Applies to messages and composing.</p>
        </div>
        <div class="settings-field">
          <label
            >Chat content width<select
              value={appearance.contentWidth}
              aria-describedby="content-width-help"
              onchange={(e) =>
                changeAppearance({
                  ...appearance,
                  contentWidth: e.currentTarget.value as AppearancePreferences['contentWidth'],
                })}
            >
              <option value="compact">Compact</option><option value="comfortable"
                >Comfortable</option
              ><option value="wide">Wide</option>
            </select></label
          >
          <p class="hint" id="content-width-help">The reading column adapts to smaller windows.</p>
        </div>
        {#if !appearanceSaved}<p class="error" role="alert">
            Applied for this session. Device storage is unavailable, so these preferences could not
            be saved.
          </p>{/if}
      {:else if section === 'providers'}
        <h3>Providers</h3>
        {#each providers as provider}
          <section class="provider-block" aria-label={`${provider.name} settings`}>
            <div class="settings-intro">
              <div class="provider-heading">
                <strong>{provider.name}</strong><span class="provider-state"
                  >{provider.configured ? 'Configured' : 'Not configured'}</span
                >
              </div>
              <p class="hint">{catalogueState(provider.id)}</p>
            </div>
            <div class="settings-field">
              <label
                >API key<input
                  type="password"
                  autocomplete="off"
                  bind:value={keys[provider.id]}
                  disabled={removals[provider.id]}
                  placeholder={provider.configured
                    ? 'Leave blank to keep the saved key'
                    : 'Enter an API key'}
                /></label
              >
              {#if provider.configured}<label class="inline">
                  <input type="checkbox" bind:checked={removals[provider.id]} />Remove saved key
                </label>{/if}
            </div>
            <button
              class="secondary"
              type="button"
              disabled={!provider.configured || refreshing !== null || busy}
              onclick={() => refresh(provider.id)}
              >{refreshing === provider.id ? 'Refreshing…' : 'Refresh models'}</button
            >
          </section>
        {/each}
        <p class="hint">
          Keys are stored in local SQLite and never displayed here. Save a replacement before
          refreshing its catalogue.
        </p>
      {:else if section === 'web'}
        <div class="settings-intro">
          <h3>Web</h3>
          <p class="hint">
            Web starts Off in each new conversation. With Auto, the model may search the live web
            when useful.
          </p>
        </div>
        <div class="settings-field">
          <label
            >OpenRouter search engine<select
              bind:value={searchEngine}
              aria-describedby="search-engine-help"
            >
              <option value="auto">Auto</option><option value="native">Native</option>
              <option value="exa">Exa</option><option value="parallel">Parallel</option>
              <option value="perplexity">Perplexity</option>
            </select></label
          >
          <p class="hint" id="search-engine-help">
            Auto lets OpenRouter select an available engine. The effective engine and separate web
            cost may be unknown.
          </p>
        </div>
        <div class="settings-field">
          <label
            >Maximum web tool calls per response<select
              value={String(maxWebToolCalls)}
              aria-describedby="web-limit-help"
              onchange={(event) =>
                (maxWebToolCalls = Number(event.currentTarget.value) as WebToolLimit)}
            >
              <option value="1">1</option><option value="3">3</option><option value="5">5</option>
            </select></label
          >
          <p class="hint" id="web-limit-help">
            Providers enforce this budget using their supported tool-call limits. OpenRouter counts
            search and fetch together.
          </p>
        </div>
        <div class="settings-notes">
          <p class="hint">
            Search engines may have separate per-call charges. Provider-reported request cost
            remains authoritative where available.
          </p>
          <p class="hint">
            Enabling Web Auto may send search queries to OpenAI, OpenRouter and/or the configured
            OpenRouter search engine.
          </p>
        </div>
      {:else if section === 'instructions'}
        <div class="settings-intro">
          <h3>Instructions</h3>
          <p class="hint">Applied to every conversation, alongside any assistant instructions.</p>
        </div>
        <div class="settings-field">
          <label
            >Global personal instructions<textarea
              class="instructions"
              bind:value={instructions}
              placeholder="Instructions that apply to every conversation…"></textarea></label
          >
        </div>
      {:else if section === 'history'}
        <div class="settings-intro">
          <h3>Data & history</h3>
          <p class="hint">Find and manage saved conversations, including archived chats.</p>
        </div>
        <div class="settings-history-actions">
          <button
            class="secondary"
            type="button"
            onclick={() => dialog.requestClose(() => onHistory(false))}>All conversations</button
          >
          <button
            class="secondary"
            type="button"
            onclick={() => dialog.requestClose(() => onHistory(true))}
            >Archived conversations</button
          >
        </div>
      {:else}
        <h3>Usage & budget</h3>
        <div class="settings-field">
          <label
            >Optional monthly budget in USD<input
              type="number"
              min="0"
              step="0.01"
              value={budget}
              oninput={(e) => (budget = e.currentTarget.value)}
              placeholder="No budget"
              aria-describedby="budget-help"
            /></label
          >
          <p class="hint" id="budget-help">
            The monthly budget uses accounted cost: provider-reported cost plus locally estimated
            cost. Estimates remain labelled. Responses with unknown cost are excluded, so the budget
            view may be incomplete.
          </p>
        </div>
        <p class="hint">
          Today and This month use this device's local calendar. Open Usage to inspect costs, tokens
          and model breakdowns.
        </p>
        <div>
          <button class="secondary" type="button" onclick={() => dialog.requestClose(onUsage)}
            >Open Usage</button
          >
        </div>
      {/if}
    </section>
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div slot="footer" let:close>
    <button class="secondary" type="button" onclick={close}>{dirty ? 'Cancel' : 'Close'}</button>
    {#if dirty}<button
        class="primary"
        type="button"
        disabled={busy || refreshing !== null}
        onclick={submit}>{busy ? 'Saving…' : 'Save settings'}</button
      >{/if}
  </div>
</Dialog>
