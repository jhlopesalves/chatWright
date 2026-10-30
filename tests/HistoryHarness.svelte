<script lang="ts">
  import { onMount } from 'svelte';
  import MessageTimeline from '../src/components/MessageTimeline.svelte';
  import type { createConversationSession } from '../src/lib/conversation-session';
  export let session: ReturnType<typeof createConversationSession>;
  export let id: string;
  export let target: string | null = null;
  onMount(() => {
    void session.open(id, target);
    return session.dispose;
  });
</script>

<MessageTimeline
  messages={$session.page.messages}
  models={[]}
  conversationId={id}
  loading={$session.loading}
  hasMoreBefore={$session.page.hasMoreBefore}
  hasMoreAfter={$session.page.hasMoreAfter}
  loadingBefore={$session.loadingBefore}
  loadingAfter={$session.loadingAfter}
  targetMessageId={$session.targetId}
  onLoadBefore={() => session.loadMore('before')}
  onLoadAfter={() => session.loadMore('after')}
  onLatest={session.latest}
  onBranch={() => {}}
  onRetry={() => {}}
/>
