<script lang="ts">
  import { tick } from 'svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import type { Message, Model } from '../lib/types';
  import { providerName } from '../lib/types';
  import MarkdownContent from './MarkdownContent.svelte';
  import Icon from './Icon.svelte';
  import { displaySources, safeWebUrl } from '../lib/web';
  import { formatUsd } from '../lib/usage';
  import AttachmentCard from './AttachmentCard.svelte';
  import EditMessage from './EditMessage.svelte';
  import MessageSurface from './MessageSurface.svelte';
  export let activityDisabled = false;
  export let onActivityAnswer: (id: string, content: string) => Promise<boolean> = async () =>
    false;
  import { artifactCandidates, type ArtifactCandidate } from '../lib/artifacts';
  export let message: Message;
  export let streaming = false;
  export let highlighted = false;
  let copyStatus = '';
  let copyError = '';
  export let models: Model[] = [];
  export let canBranch = false;
  export let branchDisabled = false;
  export let onBranch: () => void = () => {};
  export let canRegenerate = false;
  export let onRegenerate: () => void = () => {};
  export let canEdit = false;
  export let editing = false;
  export let onEdit: () => void = () => {};
  export let onCancelEdit: () => void = () => {};
  export let onSendEdit: (content: string) => Promise<void> = async () => {};
  let editButton: HTMLButtonElement;
  export let onArtifact: (
    artifact: ArtifactCandidate,
    trigger: HTMLButtonElement,
  ) => void = () => {};
  $: artifacts =
    message.role === 'assistant' && message.status === 'complete' && !streaming
      ? artifactCandidates(message.content, message.id)
      : [];
  function cancelEdit() {
    onCancelEdit();
    void tick().then(() => editButton?.focus());
  }
  $: modelName =
    models.find((model) => model.providerId === message.providerId && model.id === message.modelId)
      ?.name ?? message.modelId;
  $: usageTitle = [
    message.cachedInputTokens
      ? `${message.cachedInputTokens.toLocaleString()} cached input tokens`
      : '',
    message.cacheWriteInputTokens
      ? `${message.cacheWriteInputTokens.toLocaleString()} cache-write input tokens`
      : '',
    message.reasoningTokens ? 'Reasoning tokens are included in output' : '',
  ]
    .filter(Boolean)
    .join(' · ');
  $: estimateProvenance =
    message.pricingSnapshot?.model?.provenance ?? message.pricingSnapshot?.provenance;
  $: estimateTitle =
    message.costSource === 'local-estimate'
      ? `Estimated from ${
          estimateProvenance?.kind === 'openai-documentation'
            ? 'official OpenAI pricing'
            : 'cached OpenRouter catalogue pricing'
        }${
          estimateProvenance?.verifiedAt ? ` verified ${estimateProvenance.verifiedAt}` : ''
        }. Pricing was saved at completion.`
      : '';
  let linkError = '';
  let sourcesOpen = false;
  let detailsOpen = false;
  $: sources = displaySources(message.web?.sources ?? []).sources;
  $: partialCost =
    message.web?.cost.unknown && !message.web.cost.includedInReportedTotal ? ' (partial)' : '';
  async function copy() {
    try {
      await navigator.clipboard.writeText(message.content);
      copyStatus = 'Message copied';
    } catch (e) {
      copyError = `Could not copy message: ${String(e)}`;
    }
  }
  async function markdownClick(event: MouseEvent) {
    const anchor = (event.target as HTMLElement).closest<HTMLAnchorElement>('a[href]');
    if (!anchor) return;
    event.preventDefault();
    // Citations and Sources use HTTP(S) only. Ordinary Markdown retains its existing mail links.
    const href = anchor.getAttribute('href') ?? '';
    try {
      const url = new URL(href);
      if (anchor.dataset.webCitation && !safeWebUrl(href)) return;
      if (!['https:', 'http:', 'mailto:'].includes(url.protocol)) return;
      await openUrl(url.href);
      linkError = '';
    } catch (error) {
      linkError = `Could not open link: ${String(error)}`;
    }
  }
</script>

<article
  class:user={message.role === 'user'}
  class:assistant={message.role === 'assistant'}
  class="message"
  class:search-target={highlighted}
  class:editing
  data-message-id={message.id}
  tabindex="-1"
>
  <span class="sr-only">{message.role === 'user' ? 'You' : 'Assistant'}</span>
  {#if highlighted}<span class="search-match-label">Search match</span>{/if}
  {#if editing && message.role === 'user'}
    <EditMessage
      original={message.content}
      disabled={branchDisabled}
      onCancel={cancelEdit}
      onSend={onSendEdit}
    />
  {:else}<MarkdownContent
      content={message.content || (streaming ? '…' : '')}
      citations={message.web?.citations ?? []}
      sources={message.web?.sources ?? []}
      {streaming}
    />{/if}
  {#if message.role === 'assistant'}{#each (message.surfaces ?? []).slice(0, 8) as surface (surface.id)}<MessageSurface
        {surface}
        disabled={activityDisabled || streaming}
        onAnswer={onActivityAnswer}
      />{/each}{/if}
  {#if message.role === 'user' && message.requestModes?.length}<p class="message-mode-provenance">
      {message.requestModes.map((mode) => (mode === 'study' ? 'Study' : 'Visual')).join(' · ')}
    </p>{/if}
  {#if message.attachments?.length}<div
      class="attachment-list sent-attachments"
      aria-label="Message attachments"
    >
      {#each message.attachments as attachment (attachment.id)}
        {#if editing}<span class="hint">{attachment.originalName} · kept in edited branch</span>
        {:else}<AttachmentCard {attachment} />{/if}
      {/each}
    </div>{/if}
  {#if linkError}<p class="error small" role="alert">{linkError}</p>{/if}
  {#if message.error}<p class="error small">{message.error}</p>{/if}
  {#if message.role === 'assistant' && message.web?.used}
    <div class="message-web-meta">
      {#if sources.length}<button
          class="subtle"
          type="button"
          aria-expanded={sourcesOpen}
          onclick={() => (sourcesOpen = !sourcesOpen)}>Sources · {sources.length}</button
        >{/if}
    </div>
    {#if sourcesOpen}
      <div class="message-sources" onclick={markdownClick} role="presentation">
        <ol aria-label="Web sources">
          {#each sources as source (source.url)}<li value={source.number}>
              <a href={source.url} data-web-citation="true">{source.title}</a>
              {#if source.title !== source.hostname}<span> — {source.hostname}</span>{/if}<small>
                · {source.cited ? 'Cited' : 'Consulted'}</small
              >
            </li>{/each}
        </ol>
      </div>
    {/if}
  {/if}
  {#if message.web?.warning}<p class="hint citation-warning">{message.web.warning}</p>{/if}
  {#if !editing}<div class="message-foot">
      <div class="message-actions" role="group" aria-label="Message actions">
        {#each artifacts as artifact, index (artifact.id)}
          <button
            class="subtle artifact-open-action"
            type="button"
            onclick={(event) => onArtifact(artifact, event.currentTarget)}
          >
            Open Artifact{artifacts.length > 1 ? ` ${index + 1}` : ''}
          </button>
        {/each}
        <button
          class="icon-button"
          type="button"
          onclick={copy}
          disabled={!message.content}
          aria-label="Copy"
          title="Copy message"><Icon name="copy" size={16} /></button
        >
        {#if canEdit && message.role === 'user'}<button
            bind:this={editButton}
            class="icon-button"
            type="button"
            disabled={branchDisabled}
            onclick={onEdit}
            aria-label="Edit message"
            title="Edit message"><Icon name="edit" size={16} /></button
          >{/if}
        {#if canRegenerate}<button
            class="icon-button"
            type="button"
            disabled={branchDisabled}
            onclick={onRegenerate}
            aria-label="Regenerate response"
            title="Regenerate response in a new chat"><Icon name="retry" size={16} /></button
          >{/if}
        {#if canBranch}<button
            class="icon-button"
            type="button"
            disabled={branchDisabled}
            onclick={onBranch}
            aria-label="Branch from here"
            title="Branch from here"><Icon name="branch" size={16} /></button
          >{/if}
        {#if message.role === 'assistant'}<button
            class="icon-button"
            type="button"
            aria-expanded={detailsOpen}
            aria-label="Request details"
            title="Request details"
            onclick={() => (detailsOpen = !detailsOpen)}><Icon name="info" size={16} /></button
          >{/if}
      </div>
      {#if message.role === 'assistant' && detailsOpen}<div
          class="request-details"
          role="region"
          aria-label="Request details"
        >
          <p>
            <time datetime={message.createdAt} title={new Date(message.createdAt).toLocaleString()}
              >{new Date(message.createdAt).toLocaleString()}</time
            >
          </p>
          {#if message.modelId}<p title={message.modelId}>
              {modelName} via {providerName(message.providerId ?? 'openrouter')}
            </p>{/if}
          {#if message.usageLocal === true && (message.provenance === 'local' || message.provenance === 'legacy_unknown')}<p
            >
              {#if message.costSource === 'provider-reported' && message.reportedCostUsd !== null}
                <span>{formatUsd(message.reportedCostUsd)} reported{partialCost}</span>
              {:else if message.costSource === 'local-estimate' && message.estimatedCostUsd !== null}
                <span title={estimateTitle}
                  >~{formatUsd(message.estimatedCostUsd)} estimated{partialCost}</span
                >
              {:else if message.costSource === 'mixed-accounted' && message.costUsd !== null}
                <span
                  title={`${formatUsd(message.reportedCostUsd ?? 0)} reported · ~${formatUsd(message.estimatedCostUsd ?? 0)} estimated`}
                  >{formatUsd(message.costUsd)} accounted{partialCost}</span
                >
              {:else if message.status === 'complete'}<span>Cost unknown</span>{/if}
              {#if message.status !== 'complete'}<span>{message.status}</span>{/if}
            </p>{/if}
          <p>
            {providerName(message.providerId ?? 'openrouter')} · {message.modelId ??
              'Model unknown'}
          </p>
          {#if message.provenance === 'branch_copy'}<p class="hint">
              Copied history; this branch incurred no request cost.
            </p>{:else if message.provenance === 'imported'}<p class="hint">
              Imported history; no request usage on this device.
            </p>{:else if message.provenance === 'legacy_unknown' && message.usageLocal === false}<p
              class="hint"
            >
              Historical origin unconfirmed; excluded from local request usage.
            </p>{:else if message.usageLocal !== true || !message.provenance}<p class="hint">
              Acquisition metadata unavailable; local request usage cannot be confirmed.
            </p>{:else}
            {#if message.promptTokens !== null || message.completionTokens !== null}<p
                title={usageTitle}
              >
                {message.promptTokens?.toLocaleString() ?? '?'} in · {message.completionTokens?.toLocaleString() ??
                  '?'} out
                {#if message.reasoningTokens}
                  · {message.reasoningTokens.toLocaleString()} reasoning (included in output){/if}
              </p>{/if}
            {#if message.cachedInputTokens}<p>
                Cached input: {message.cachedInputTokens.toLocaleString()}
              </p>{/if}
            {#if message.cacheWriteInputTokens}<p>
                Cache-write input: {message.cacheWriteInputTokens.toLocaleString()}
              </p>{/if}
            {#if message.totalTokens !== null}<p>
                Total tokens: {message.totalTokens.toLocaleString()}
              </p>{/if}
            {#if message.serviceTier}<p>Service tier: {message.serviceTier}</p>{/if}
            {#if message.requestId}<p>Request: {message.requestId}</p>{/if}
            {#if estimateTitle}<p class="hint">{estimateTitle}</p>{/if}
            {#if message.costSource === 'mixed-accounted'}<p class="hint">
                {formatUsd(message.reportedCostUsd ?? 0)} reported · ~{formatUsd(
                  message.estimatedCostUsd ?? 0,
                )} estimated.
              </p>{/if}
            {#if message.web?.used}
              {#if message.web.cost.includedInReportedTotal}<p class="hint">
                  Web/tool use is included in the reported request total{message.web.cost
                    .reportedCostUsd == null
                    ? '; a separate web cost was not supplied'
                    : ''}.
                </p>{/if}
              {#if message.web.cost.reportedCostUsd != null}<p class="hint">
                  Web cost: {formatUsd(message.web.cost.reportedCostUsd)} reported{message.web.cost
                    .unknown
                    ? ' (known subtotal)'
                    : ''}.
                </p>
              {/if}
              {#if message.web.cost.estimatedCostUsd != null}<p class="hint">
                  Web cost: ~{formatUsd(message.web.cost.estimatedCostUsd)} estimated{message.web
                    .cost.unknown
                    ? ' (known subtotal)'
                    : ''}.
                </p>{/if}
              {#if message.web.cost.unknown && !message.web.cost.includedInReportedTotal}<p
                  class="hint"
                >
                  Request accounting may be incomplete; some model or web charges are unknown.
                </p>{/if}
            {/if}
          {/if}
          {#if message.toolRuns?.length}
            <section aria-label="Tools">
              <p><strong>Tools</strong></p>
              {#each message.toolRuns as run (run.id)}
                <details>
                  <summary>{run.toolName} · {run.status}</summary>
                  <p>Arguments</p>
                  <pre class="raw-preview">{JSON.stringify(run.arguments, null, 2)}</pre>
                  <p>Result</p>
                  <pre class="raw-preview">{JSON.stringify(run.result, null, 2)}</pre>
                  {#if run.error}<p class="error">{run.error}</p>{/if}
                  {#if run.providerRequestId}<p>Request: {run.providerRequestId}</p>{/if}
                </details>
              {/each}
            </section>
          {/if}
          {#if message.pricingSnapshot?.usageIncomplete}<p class="hint">
              Token counts are a known subtotal; some provider usage was not supplied.
            </p>{/if}
          {#if message.pricingSnapshot && 'incomplete' in message.pricingSnapshot && message.pricingSnapshot.incomplete}<p
              class="hint"
            >
              Request accounting is incomplete; shown amounts are a known subtotal.
            </p>{/if}
        </div>{/if}
    </div>{/if}
  <span class="sr-only" role="status">{copyStatus}</span>
  {#if copyError}<p class="error small" role="alert">{copyError}</p>{/if}
</article>
