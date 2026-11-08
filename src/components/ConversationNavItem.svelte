<script lang="ts">
  import type { Conversation, ConversationAction } from '../lib/types';
  import ConversationActions from './ConversationActions.svelte';
  import Icon from './Icon.svelte';

  export let conversation: Conversation;
  export let selected: boolean;
  export let assistantName = '';
  export let child = false;
  export let onSelect: (id: string) => void;
  export let onAction: (action: ConversationAction, conversation: Conversation) => void;
</script>

<div class="conversation-nav-row" class:active={selected}>
  <button
    class="conversation-nav-item"
    class:child
    class:active={selected}
    aria-current={selected ? 'page' : undefined}
    title={conversation.title}
    data-conversation-id={conversation.id}
    onclick={() => onSelect(conversation.id)}
  >
    <span class="conversation-nav-title">{conversation.title}</span>
    {#if selected}<span class="navigation-check" aria-hidden="true"
        ><Icon name="check" size={14} /></span
      >{/if}
    {#if assistantName}<small>{assistantName}</small>{/if}
  </button>
  <ConversationActions
    {conversation}
    pending={conversation.id.startsWith('pending:')}
    row
    {onAction}
  />
</div>
