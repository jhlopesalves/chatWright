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
  import Select from './Select.svelte';
  import Icon from './Icon.svelte';
  import { catalogueUpdatedLabel } from '../lib/dates';
  export let settings: Settings;
  export let initialSection: 'providers' | undefined = undefined;
  export let models: Model[] = [];
  export let refreshingProviders: ProviderId[] = [];
  export let refreshErrors: Partial<Record<ProviderId, string>> = {};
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
  let dialog: Dialog;
  type Section = 'appearance' | 'providers' | 'web' | 'instructions' | 'history' | 'budget';
  let section: Section =
    initialSection ??
    (settings.hasOpenrouterKey || settings.hasOpenaiKey ? 'appearance' : 'providers');
  const sections: { id: Section; label: string }[] = [
    { id: 'appearance', label: 'Appearance' },
    { id: 'providers', label: 'Providers' },
    { id: 'web', label: 'Web' },
    { id: 'instructions', label: 'Instructions' },
    { id: 'history', label: 'Data & history' },
    { id: 'budget', label: 'Budget' },
  ];
  let instructions = settings.personalInstructions;
  let budget = settings.monthlyBudget?.toString() ?? '';
  let searchEngine: OpenrouterSearchEngine = settings.openrouterSearchEngine ?? 'auto';
  let maxWebToolCalls: WebToolLimit = settings.maxWebToolCalls ?? 3;
  let keys: Record<ProviderId, string> = { openrouter: '', openai: '' };
  let removals: Record<ProviderId, boolean> = { openrouter: false, openai: false };
  let busy = false;
  let error = '';
  let appearanceSaved = true;
  let advancedWeb = false;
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
    return {
      summary: catalogue.length
        ? `${catalogue.length.toLocaleString()} ${catalogue.length === 1 ? 'model' : 'models'}${fetchedAt ? ` · ${catalogueUpdatedLabel(fetchedAt)}` : ''}${catalogue.some((model) => model.metadata?.catalogueCredentialChanged) ? ' · provider configuration changed; refresh required' : ''}`
        : 'No models. Refresh the catalogue after saving a key.',
      exact: fetchedAt
        ? `Fetched ${new Date(fetchedAt).toLocaleString()} (${fetchedAt})`
        : undefined,
    };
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
</script>

<Dialog
  bind:this={dialog}
  title="Settings"
  {dirty}
  showFooter={dirty}
  settingsLayout
  initialFocus="dialog"
  {onClose}
>
  <div class="settings-layout">
    <nav class="settings-nav" aria-label="Settings sections">
      {#each sections as item}<button
          type="button"
          aria-pressed={section === item.id}
          onclick={() => (section = item.id)}
          ><span>{item.label}</span>{#if section === item.id}<span
              class="navigation-check"
              aria-hidden="true"><Icon name="check" size={14} /></span
            >{/if}</button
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
          <Select
            label="Theme"
            value={appearance.theme}
            describedby="theme-help"
            options={[
              { value: 'system', label: 'System' },
              { value: 'light', label: 'Light' },
              { value: 'dark', label: 'Dark' },
            ]}
            onChange={(value) =>
              changeAppearance({ ...appearance, theme: value as AppearancePreferences['theme'] })}
          />
          <p class="hint" id="theme-help">System follows your device's light or dark appearance.</p>
        </div>
        <div class="settings-field">
          <Select
            label="Chat text size"
            value={appearance.textSize}
            describedby="text-size-help"
            options={[
              { value: 'small', label: 'Small' },
              { value: 'default', label: 'Default' },
              { value: 'large', label: 'Large' },
            ]}
            onChange={(value) =>
              changeAppearance({
                ...appearance,
                textSize: value as AppearancePreferences['textSize'],
              })}
          />
          <p class="hint" id="text-size-help">Applies to messages and composing.</p>
        </div>
        <div class="settings-field">
          <Select
            label="Chat content width"
            value={appearance.contentWidth}
            describedby="content-width-help"
            options={[
              { value: 'compact', label: 'Compact' },
              { value: 'comfortable', label: 'Comfortable' },
              { value: 'wide', label: 'Wide' },
            ]}
            onChange={(value) =>
              changeAppearance({
                ...appearance,
                contentWidth: value as AppearancePreferences['contentWidth'],
              })}
          />
          <p class="hint" id="content-width-help">The reading column adapts to smaller windows.</p>
        </div>
        {#if !appearanceSaved}<p class="error" role="alert">
            Applied for this session. Device storage is unavailable, so these preferences could not
            be saved.
          </p>{/if}
      {:else if section === 'providers'}
        <h3>Providers</h3>
        {#each providers as provider}
          {@const catalogue = catalogueState(provider.id)}
          <section class="provider-block" aria-label={`${provider.name} settings`}>
            <div class="settings-intro">
              <div class="provider-heading">
                <strong>{provider.name}</strong><span class="provider-state"
                  >{provider.configured ? 'Configured' : 'Not configured'}</span
                >
              </div>
              <p class="hint" title={catalogue.exact}>{catalogue.summary}</p>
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
              disabled={!provider.configured || refreshingProviders.includes(provider.id) || busy}
              onclick={() => onRefresh(provider.id)}
              >{refreshingProviders.includes(provider.id)
                ? 'Refreshing…'
                : 'Refresh models'}</button
            >
            {#if refreshErrors[provider.id]}<p class="error" role="alert">
                {refreshErrors[provider.id]}
              </p>{/if}
          </section>
        {/each}
        <p class="hint">
          Keys are stored in local SQLite and never displayed here. Save a replacement before
          refreshing its catalogue.
        </p>
        <p class="hint">A catalogue refresh does not confirm access to every listed model.</p>
      {:else if section === 'web'}
        <div class="settings-intro">
          <h3>Web</h3>
          <p class="hint">
            Web starts Off in each new conversation. With Auto, the model may search the live web
            when useful.
          </p>
        </div>
        <div class="settings-field">
          <Select
            label="OpenRouter search engine"
            value={searchEngine}
            describedby="search-engine-help"
            options={[
              { value: 'auto', label: 'Auto' },
              { value: 'native', label: 'Native' },
              { value: 'exa', label: 'Exa' },
              { value: 'parallel', label: 'Parallel' },
              { value: 'perplexity', label: 'Perplexity' },
            ]}
            onChange={(value) => (searchEngine = value as OpenrouterSearchEngine)}
          />
          <p class="hint" id="search-engine-help">
            Auto lets OpenRouter select an available engine.
          </p>
        </div>
        <div class="web-advanced">
          <button
            class="subtle advanced-toggle"
            type="button"
            aria-expanded={advancedWeb}
            aria-controls="web-advanced"
            onclick={() => (advancedWeb = !advancedWeb)}
          >
            Advanced<Icon name={advancedWeb ? 'up' : 'down'} size={15} />
          </button>
          {#if advancedWeb}
            <div
              id="web-advanced"
              class="advanced-content"
              role="region"
              aria-label="Advanced Web settings"
            >
              <div class="settings-field">
                <Select
                  label="Maximum web tool calls per response"
                  value={String(maxWebToolCalls)}
                  describedby="web-limit-help"
                  options={[1, 3, 5].map((value) => ({
                    value: String(value),
                    label: String(value),
                  }))}
                  onChange={(value) => (maxWebToolCalls = Number(value) as WebToolLimit)}
                />
                <p class="hint" id="web-limit-help">
                  Providers enforce this budget using their supported tool-call limits. OpenRouter
                  counts search and fetch together.
                </p>
              </div>
              <div class="settings-notes">
                <p class="hint">The effective engine and separate web cost may be unknown.</p>
                <p class="hint">
                  Search engines may have separate per-call charges. Provider-reported request cost
                  remains authoritative where available.
                </p>
                <p class="hint">
                  Enabling Web Auto may send search queries to OpenAI, OpenRouter and/or the
                  configured OpenRouter search engine.
                </p>
              </div>
            </div>
          {/if}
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
        <h3>Budget</h3>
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
      {/if}
    </section>
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div slot="footer" let:close>
    <button class="secondary" type="button" onclick={close}>Cancel</button>
    <button
      class="primary"
      type="button"
      disabled={busy || refreshingProviders.length > 0}
      onclick={submit}>{busy ? 'Saving…' : 'Save changes'}</button
    >
  </div>
</Dialog>
