<script lang="ts">
  import { providerName, type Model, type UsageSummary } from '../lib/types';
  import { formatAggregateCost, formatUsd } from '../lib/usage';
  import Dialog from './Dialog.svelte';
  export let conversation: UsageSummary | null;
  export let day: UsageSummary | null;
  export let month: UsageSummary | null;
  export let budget: number | null;
  export let models: Model[] = [];
  export let error = '';
  export let onClose: () => void;
  let scope: 'conversation' | 'day' | 'month' = conversation ? 'conversation' : 'month';
  $: selected = scope === 'conversation' ? conversation : scope === 'day' ? day : month;
  $: budgetPercent =
    budget !== null && month
      ? budget === 0
        ? month.costUsd > 0
          ? 100
          : 0
        : (month.costUsd / budget) * 100
      : 0;
  function modelName(providerId: string, modelId: string) {
    return (
      models.find((model) => model.providerId === providerId && model.id === modelId)?.name ??
      modelId
    );
  }
</script>

<Dialog title="Usage and cost" wide usageLayout {onClose}>
  {#if error}<p class="error small" role="alert">{error}</p>{/if}
  <div class="scope-switch" role="group" aria-label="Usage scope">
    {#each [{ id: 'conversation', label: 'This conversation', data: conversation }, { id: 'day', label: 'Today', data: day }, { id: 'month', label: 'This month', data: month }] as option}
      <button
        type="button"
        aria-pressed={scope === option.id}
        disabled={!option.data}
        onclick={() => (scope = option.id as typeof scope)}>{option.label}</button
      >
    {/each}
  </div>
  {#if selected}
    <section class="usage-cost-card" aria-label="Accounted cost for selected scope">
      <span class="field-title">Accounted cost</span>
      <strong class="usage-total">{formatAggregateCost(selected)}</strong>
      <div class="cost-portions">
        {#if selected.reportedCostUsd > 0 && selected.estimatedCostUsd > 0}<span
            >{formatUsd(selected.reportedCostUsd)} reported · ~{formatUsd(
              selected.estimatedCostUsd,
            )} estimated</span
          >{/if}
        {#if selected.costUsd === 0}<span>No accounted charges in this scope.</span>{/if}
      </div>
      {#if selected.unknownCostCount > 0}<p class="hint">
          {selected.unknownCostCount.toLocaleString()} responses with unknown cost. Accounted total is
          incomplete.
        </p>{/if}
    </section>
    <div class="usage-token-groups" aria-label="Token usage for selected scope">
      <section class="usage-token-group" aria-label="Input tokens">
        <h3>Input tokens</h3>
        <strong class="usage-token-total">{selected.promptTokens.toLocaleString()}</strong>
        {#if selected.cachedInputTokens > 0 || selected.cacheWriteInputTokens > 0}
          <div class="usage-token-details">
            <p class="hint">Within input</p>
            <dl>
              {#if selected.cachedInputTokens > 0}<div>
                  <dt>Cached input</dt>
                  <dd>{selected.cachedInputTokens.toLocaleString()}</dd>
                </div>{/if}
              {#if selected.cacheWriteInputTokens > 0}<div>
                  <dt>Cache-write input</dt>
                  <dd>{selected.cacheWriteInputTokens.toLocaleString()}</dd>
                </div>{/if}
            </dl>
          </div>
        {/if}
      </section>
      <section class="usage-token-group" aria-label="Output tokens">
        <h3>Output tokens</h3>
        <strong class="usage-token-total">{selected.completionTokens.toLocaleString()}</strong>
        {#if selected.reasoningTokens > 0}
          <div class="usage-token-details">
            <p class="hint">Within output</p>
            <dl>
              <div>
                <dt>Reasoning</dt>
                <dd>{selected.reasoningTokens.toLocaleString()}</dd>
              </div>
            </dl>
          </div>
        {/if}
      </section>
    </div>
    {#if (selected.webEnabledResponseCount ?? 0) > 0 || (selected.webResponseCount ?? 0) > 0}
      <section class="usage-web" aria-label="Web usage for selected scope">
        <h3>Web access</h3>
        <div class="usage-metrics">
          <div>
            <span>Web searches</span><strong
              >{(selected.webSearchCount ?? 0).toLocaleString()}</strong
            >
          </div>
          <div>
            <span>Responses using web</span><strong
              >{(selected.webResponseCount ?? 0).toLocaleString()}</strong
            >
          </div>
          <div>
            <span>Web-enabled responses</span><strong
              >{(selected.webEnabledResponseCount ?? 0).toLocaleString()}</strong
            ><small>Includes unused web availability</small>
          </div>
        </div>
        {#if (selected.reportedWebCostUsd ?? 0) > 0 || (selected.estimatedWebCostUsd ?? 0) > 0}<p
            class="hint"
          >
            Separate web cost:
            {#if selected.reportedWebCostUsd}{formatUsd(selected.reportedWebCostUsd)} reported{/if}
            {#if selected.estimatedWebCostUsd}{selected.reportedWebCostUsd ? ' · ' : ''}~{formatUsd(
                selected.estimatedWebCostUsd,
              )} estimated{/if}. Included once in accounted cost.
          </p>{/if}
        {#if selected.inseparableWebCostCount}<p class="hint">
            {selected.inseparableWebCostCount} web-inclusive reported {selected.inseparableWebCostCount ===
            1
              ? 'request has'
              : 'requests have'} no separate web-cost breakdown.
          </p>{/if}
        {#if selected.unknownWebCostCount}<p class="hint">
            {selected.unknownWebCostCount}
            {selected.unknownWebCostCount === 1 ? 'response has' : 'responses have'} incomplete web request
            accounting.
          </p>{/if}
      </section>
    {/if}
  {/if}
  {#if budget !== null && month}
    <section class="usage-budget" aria-label="Monthly budget">
      <div class="usage-section-heading">
        <h3>Monthly budget</h3>
        <span class:warning={budgetPercent >= 80}>{Math.round(budgetPercent)}% used</span>
      </div>
      <p><strong>{formatAggregateCost(month)}</strong> / ${budget.toFixed(2)}</p>
      <progress
        max="100"
        value={Math.min(100, budgetPercent)}
        aria-label="Monthly accounted-cost budget"
        aria-valuetext={`${formatAggregateCost(month)} of $${budget.toFixed(2)}; ${Math.round(budgetPercent)}% used`}
      ></progress>
      <p class="hint">
        This local calendar month · {month.costUsd === 0
          ? 'no accounted charges'
          : month.reportedCostUsd > 0 && month.estimatedCostUsd > 0
            ? 'includes local estimates'
            : month.estimatedCostUsd > 0
              ? 'locally estimated cost'
              : 'provider-reported cost'}.
      </p>
      {#if month.unknownCostCount > 0}<p class="hint">
          Budget view is incomplete: {month.unknownCostCount.toLocaleString()} responses have unknown
          amounts. Known cost components are included; unknown amounts are excluded.
        </p>{/if}
      {#if budget === 0}<p class="hint">
          The budget is $0.00; any accounted charge exceeds it.
        </p>{/if}
    </section>
  {/if}
  {#if selected}
    <section class="usage-models" aria-label="Model breakdown">
      <h3>Model breakdown</h3>
      {#each selected.byModel as model}
        <div class="usage-model">
          <div class="usage-model-heading">
            <span title={model.modelId}
              ><strong>{modelName(model.providerId, model.modelId)}</strong><small
                >{providerName(model.providerId)}</small
              ></span
            >
            <div class="model-cost">
              {#if model.costUsd > 0}<strong>{formatAggregateCost(model)}</strong>{/if}
              {#if (model.reportedCostUsd > 0 && model.estimatedCostUsd > 0) || model.unknownCostCount > 0 || model.costUsd === 0}<small
                >
                  {#if model.reportedCostUsd > 0 && model.estimatedCostUsd > 0}
                    {formatUsd(model.reportedCostUsd)} reported · ~{formatUsd(
                      model.estimatedCostUsd,
                    )} estimated
                  {/if}
                  {#if model.unknownCostCount > 0}{model.reportedCostUsd > 0 &&
                    model.estimatedCostUsd > 0
                      ? ' · '
                      : ''}{model.unknownCostCount} unknown{/if}
                  {#if model.costUsd === 0 && model.unknownCostCount === 0}No accounted charges{/if}
                </small>{/if}
            </div>
          </div>
          {#if selected.costUsd > 0 && model.costUsd > 0}
            <div
              class="cost-bar"
              aria-label={`${modelName(model.providerId, model.modelId)} via ${providerName(model.providerId)}: ${Math.round((model.costUsd / selected.costUsd) * 100)}% of accounted cost`}
            >
              <span
                class="reported"
                style:width={`${(model.reportedCostUsd / selected.costUsd) * 100}%`}
              ></span>
              <span
                class="estimated"
                style:width={`${(model.estimatedCostUsd / selected.costUsd) * 100}%`}
              ></span>
            </div>
          {/if}
        </div>
      {:else}<p class="hint">No completed responses in this scope.</p>{/each}
      <p class="hint">
        Bars show each route's share of accounted cost. Hatched portions are local estimates.
      </p>
    </section>
  {/if}
</Dialog>
