<script lang="ts">
  import { onMount, tick } from 'svelte';
  import ChatMessage from './ChatMessage.svelte';
  import Icon from './Icon.svelte';
  import { startsLocalDate, dateLabel } from '../lib/dates';
  import type { Message, Model } from '../lib/types';
  import type { ArtifactCandidate } from '../lib/artifacts';
  import {
    captureScrollAnchor,
    restoreScrollAnchor,
    type ScrollAnchor,
  } from '../lib/scroll-anchor';
  export let messages: Message[];
  export let models: Model[];
  export let conversationId: string;
  export let loading = false;
  export let sending = false;
  export let branching = false;
  export let pending = false;
  export let failedTurn = false;
  export let targetMessageId: string | null = null;
  export let hasMoreBefore = false;
  export let hasMoreAfter = false;
  export let loadingBefore = false;
  export let loadingAfter = false;
  export let historyError = '';
  export let onLoadBefore: () => Promise<void> = async () => {};
  export let onLoadAfter: () => Promise<void> = async () => {};
  export let onLatest: () => Promise<void> = async () => {};
  export let onBranch: (message: Message) => void;
  export let onRetry: () => void;
  export let onActivityAnswer: (id: string, content: string) => Promise<boolean> = async () =>
    false;
  export let onRegenerate: (prompt: Message) => void = () => {};
  export let onEdit: (message: Message, content: string) => Promise<void> = async () => {};
  let editingId: string | null = null;
  export let onArtifact: (
    artifact: ArtifactCandidate,
    trigger: HTMLButtonElement,
  ) => void = () => {};
  let scroll: HTMLDivElement;
  let pinned = true;
  let away = false;
  let lastConversation = '';
  let lastTarget: string | null = null;
  let alive = true;
  let readingAnchor: ScrollAnchor | null = null;
  let prepending = false;
  let historyIntent = false;
  let historyRevision = 0;
  let highlightedId: string | null = null;
  let highlightTimer: ReturnType<typeof setTimeout> | undefined;
  // Retried turns can contain several assistant attempts for one saved prompt.
  function precedingPrompts(items: Message[]) {
    let prompt: Message | undefined;
    return items.map((message) => {
      const previous = prompt;
      if (message.role === 'user') prompt = message;
      return previous;
    });
  }
  $: prompts = precedingPrompts(messages);
  function clearHighlight() {
    highlightedId = null;
    if (highlightTimer) clearTimeout(highlightTimer);
  }
  function distance() {
    return scroll ? scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight : 0;
  }
  function onScroll() {
    if (prepending) return;
    pinned = distance() < 100;
    away = distance() > 240 || hasMoreAfter;
    // Compensation itself emits scroll events. Keep the original reading block
    // until user input moves the viewport, including while rich content reflows.
    if (pinned) readingAnchor = null;
    else if (historyIntent || !readingAnchor) readingAnchor = captureScrollAnchor(scroll);
    if (historyIntent && !loading && !historyError) {
      if (scroll.scrollTop < 160 && hasMoreBefore && !loadingBefore) void earlier();
      else if (distance() < 160 && hasMoreAfter && !loadingAfter) void newer();
    }
  }
  async function follow() {
    await tick();
    if (alive && pinned && scroll && !prepending && !targetMessageId && !hasMoreAfter)
      scroll.scrollTop = scroll.scrollHeight;
  }
  async function jump() {
    const revision = historyRevision;
    clearHighlight();
    if (hasMoreAfter) {
      await onLatest();
      await tick();
    }
    if (!alive || revision !== historyRevision) return;
    pinned = true;
    away = false;
    const behavior = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
      ? 'instant'
      : 'smooth';
    if (scroll.scrollTo)
      scroll.scrollTo({ top: scroll.scrollHeight, behavior: behavior as ScrollBehavior });
    else scroll.scrollTop = scroll.scrollHeight;
  }
  async function locate(id: string) {
    const revision = historyRevision;
    await tick();
    if (!alive || revision !== historyRevision) return;
    const element = Array.from(
      scroll?.querySelectorAll<HTMLElement>('[data-message-id]') ?? [],
    ).find((element) => element.dataset.messageId === id);
    if (element) {
      pinned = false;
      element.scrollIntoView?.({ block: 'center', behavior: 'instant' });
      element.focus({ preventScroll: true });
      onScroll();
      highlightedId = id;
      if (highlightTimer) clearTimeout(highlightTimer);
      highlightTimer = setTimeout(clearHighlight, 3500);
    }
  }
  async function earlier() {
    if (prepending || loading || loadingBefore || !hasMoreBefore) return;
    historyIntent = false;
    pinned = false;
    prepending = true;
    const revision = historyRevision;
    const anchor = captureScrollAnchor(scroll);
    try {
      await onLoadBefore();
      await tick();
      if (!alive || revision !== historyRevision) return;
      restoreScrollAnchor(scroll, anchor, true);
      readingAnchor = anchor;
    } finally {
      if (revision === historyRevision) prepending = false;
    }
    if (!alive || revision !== historyRevision) return;
    away = distance() > 240 || hasMoreAfter;
  }
  async function newer() {
    if (prepending || loading || loadingAfter || !hasMoreAfter) return;
    const revision = historyRevision;
    historyIntent = false;
    pinned = false;
    const anchor = captureScrollAnchor(scroll);
    readingAnchor = anchor;
    await onLoadAfter();
    await tick();
    if (alive && revision === historyRevision) restoreScrollAnchor(scroll, anchor);
  }
  function resetViewport() {
    historyRevision += 1;
    prepending = false;
    pinned = true;
    away = false;
    lastTarget = null;
    readingAnchor = null;
    historyIntent = false;
    clearHighlight();
  }
  $: if (conversationId !== lastConversation) {
    lastConversation = conversationId;
    editingId = null;
    resetViewport();
  }
  // Opening another window in the same conversation invalidates old geometry too.
  $: if (loading) resetViewport();
  $: if (messages) follow();
  $: if (!loading && targetMessageId && messages.length && targetMessageId !== lastTarget) {
    lastTarget = targetMessageId;
    locate(targetMessageId);
  }
  onMount(() => {
    const observer =
      typeof ResizeObserver === 'undefined'
        ? null
        : new ResizeObserver(() => {
            if (pinned) follow();
            else if (!prepending && readingAnchor) restoreScrollAnchor(scroll, readingAnchor);
          });
    const content = scroll?.querySelector('.message-list');
    if (content) observer?.observe(content);
    const intersection =
      typeof IntersectionObserver === 'undefined'
        ? null
        : new IntersectionObserver(
            (entries) => {
              if (!historyIntent || loading || historyError) return;
              for (const entry of entries)
                if (entry.isIntersecting) {
                  if ((entry.target as HTMLElement).dataset.history === 'before' && hasMoreBefore)
                    void earlier();
                  else if (
                    (entry.target as HTMLElement).dataset.history === 'after' &&
                    hasMoreAfter
                  )
                    void newer();
                }
            },
            { root: scroll, rootMargin: '150px' },
          );
    for (const sentinel of scroll.querySelectorAll('[data-history]'))
      intersection?.observe(sentinel);
    return () => {
      alive = false;
      observer?.disconnect();
      intersection?.disconnect();
      clearHighlight();
    };
  });
</script>

<svelte:window
  onkeydown={(event) => {
    if (scroll?.contains(event.target as Node)) {
      historyIntent = true;
      clearHighlight();
    }
  }}
  ontouchmove={(event) => {
    if (scroll?.contains(event.target as Node)) {
      historyIntent = true;
      clearHighlight();
    }
  }}
  onpointerdown={(event) => {
    if (scroll?.contains(event.target as Node)) {
      historyIntent = true;
      clearHighlight();
    }
  }}
/>
<div class="timeline">
  <div
    class="chat-scroll"
    bind:this={scroll}
    onscroll={onScroll}
    aria-busy={loading}
    role="region"
    aria-label="Conversation history"
    onwheel={() => {
      historyIntent = true;
      clearHighlight();
    }}
  >
    {#if loading}<div class="conversation-loading" role="status">Loading conversation…</div>{/if}
    {#if !loading && messages.length === 0}<slot name="empty" />{/if}
    <div class="message-list">
      <div class="history-boundary" data-history="before">
        {#if hasMoreBefore}<button
            class="subtle"
            type="button"
            disabled={loadingBefore}
            onclick={earlier}
            >{loadingBefore ? 'Loading earlier messages…' : 'Load earlier messages'}</button
          >{/if}
      </div>
      {#if historyError}<p class="error small" role="alert">{historyError}</p>{/if}
      {#each messages as message, index (message.id)}
        {#if startsLocalDate(message.createdAt, messages[index - 1]?.createdAt)}<div
            class="date-separator"
          >
            <time datetime={message.createdAt}>{dateLabel(message.createdAt)}</time>
          </div>{/if}
        <ChatMessage
          {message}
          {models}
          {onArtifact}
          {onActivityAnswer}
          activityDisabled={sending || branching || loading || pending}
          streaming={sending && message.status === 'partial' && index === messages.length - 1}
          onBranch={() => onBranch(message)}
          branchDisabled={sending || branching}
          canEdit={!pending && message.role === 'user' && message.status === 'complete'}
          editing={editingId === message.id}
          onEdit={() => (editingId = message.id)}
          onCancelEdit={() => (editingId = null)}
          onSendEdit={(content) => onEdit(message, content)}
          canBranch={!pending && message.status === 'complete'}
          canRegenerate={!pending &&
            message.role === 'assistant' &&
            message.status === 'complete' &&
            prompts[index]?.status === 'complete'}
          onRegenerate={() => {
            const prompt = prompts[index];
            if (prompt) onRegenerate(prompt);
          }}
          highlighted={highlightedId === message.id}
        />
      {/each}
      {#if failedTurn}<button
          class="secondary retry"
          disabled={sending || branching}
          onclick={onRetry}>Retry response</button
        >{/if}
      <div class="history-boundary" data-history="after">
        {#if hasMoreAfter}<button
            class="subtle"
            type="button"
            disabled={loadingAfter}
            onclick={newer}
            >{loadingAfter ? 'Loading newer messages…' : 'Load newer messages'}</button
          >{/if}
      </div>
    </div>
  </div>
  {#if away || hasMoreAfter}<button
      class="jump-latest secondary"
      type="button"
      onclick={jump}
      aria-label="Jump to latest"><Icon name="down" size={14} />Latest</button
    >{/if}
</div>
