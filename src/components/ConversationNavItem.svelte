<script lang="ts">
  import type { Conversation } from '../lib/types';

  export let conversation: Conversation;
  export let selected: boolean;
  export let subtitle = '';
  export let child = false;
  export let onSelect: (id: string) => void;
</script>

<button
  class="conversation-nav-item"
  class:child
  class:active={selected}
  aria-current={selected ? 'page' : undefined}
  title={conversation.title}
  onclick={() => onSelect(conversation.id)}
>
  <span class="conversation-nav-title">{conversation.title}</span>
  {#if subtitle}<small>{subtitle}</small>{/if}
</button>
