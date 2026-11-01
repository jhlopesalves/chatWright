<script lang="ts">
  import Icon from './Icon.svelte';
  import { tick } from 'svelte';
  import type { Conversation } from '../lib/types';
  export let conversation: Conversation;
  export let pending: boolean;
  export let onRename: () => void;
  export let onPin: () => void;
  export let onArchive: () => void;
  export let onMove: () => void;
  export let onDelete: () => void;
  let open = false;
  let container: HTMLDivElement;
  let trigger: HTMLButtonElement;
  $: if (conversation.id) open = false;
  async function toggle() {
    open = !open;
    if (open) {
      await tick();
      container.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    }
  }
  function close(restore = false) {
    open = false;
    if (restore) trigger?.focus();
  }
  function choose(action: () => void) {
    close(true);
    action();
  }
  function keydown(event: KeyboardEvent) {
    if (!open || !container.contains(event.target as Node)) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      const items = [...container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
      const index = items.indexOf(document.activeElement as HTMLButtonElement);
      const next =
        event.key === 'Home'
          ? 0
          : event.key === 'End'
            ? items.length - 1
            : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
      items[next]?.focus();
    }
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !container.contains(event.target as Node)) close();
  }}
  onkeydown={keydown}
/>
<div
  class="conversation-actions"
  bind:this={container}
  onfocusout={(event) => {
    if (event.relatedTarget && !container.contains(event.relatedTarget as Node)) close();
  }}
>
  <button
    class="icon-button actions-trigger"
    bind:this={trigger}
    type="button"
    aria-label="Conversation actions"
    title="Conversation actions"
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={toggle}><Icon name="more" /></button
  >
  {#if open}
    <div class="conversation-menu" role="menu" aria-label="Conversation actions">
      {#if !pending}
        <button role="menuitem" onclick={() => choose(onRename)}>Rename</button>
        <button role="menuitem" onclick={() => choose(onPin)}
          >{conversation.pinned ? 'Unpin' : 'Pin'}</button
        >
        <button role="menuitem" onclick={() => choose(onArchive)}
          >{conversation.archived ? 'Restore' : 'Archive'}</button
        >
        <button role="menuitem" onclick={() => choose(onMove)}>Move to folder…</button>
      {/if}
      <button class="danger-text" role="menuitem" onclick={() => choose(onDelete)}
        >{pending ? 'Discard unsaved chat' : 'Delete conversation'}</button
      >
    </div>
  {/if}
</div>
