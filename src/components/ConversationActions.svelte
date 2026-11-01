<script lang="ts">
  import Icon from './Icon.svelte';
  import { tick } from 'svelte';
  import type { Conversation, ConversationAction } from '../lib/types';
  export let conversation: Conversation;
  export let pending: boolean;
  export let row = false;
  export let onAction: (action: ConversationAction, conversation: Conversation) => void;
  let open = false;
  let container: HTMLDivElement;
  let trigger: HTMLButtonElement;
  let menu: HTMLDivElement | undefined;
  $: label = row ? `Actions for ${conversation.title}` : 'Conversation actions';
  $: if (conversation.id) open = false;
  async function toggle() {
    open = !open;
    if (open) {
      await tick();
      menu?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    }
  }
  function close(restore = false) {
    open = false;
    if (restore) trigger?.focus();
  }
  function choose(action: ConversationAction) {
    const navigation = row ? container.closest<HTMLElement>('.navigation') : null;
    close(true);
    onAction(action, conversation);
    void tick().then(() => {
      if (
        !navigation?.isConnected ||
        trigger?.isConnected ||
        document.activeElement !== document.body
      )
        return;
      // Pinning moves a row; archiving removes it. Keep keyboard focus in the list.
      const replacement = [
        ...navigation.querySelectorAll<HTMLButtonElement>('[data-conversation-id]'),
      ].find((element) => element.dataset.conversationId === conversation.id);
      (replacement ?? navigation.querySelector<HTMLElement>('h2[tabindex], h1[tabindex]'))?.focus();
    });
  }
  function contains(target: EventTarget | null) {
    return target instanceof Node && (container?.contains(target) || menu?.contains(target));
  }
  function focusout(event: FocusEvent) {
    if (event.relatedTarget && !contains(event.relatedTarget)) close();
  }
  function placeMenu(node: HTMLDivElement) {
    menu = node;
    // Rows live inside a scrolling list. Keep their menus inside the navigation
    // dialog, but outside that scrollport so they cannot be clipped by it.
    const navigation = row ? container.closest<HTMLElement>('.navigation') : null;
    if (!navigation) return;
    navigation.append(node);
    const position = () => {
      const anchor = trigger.getBoundingClientRect();
      const bounds = navigation.getBoundingClientRect();
      const gap = 4;
      const left = Math.max(
        8,
        Math.min(anchor.right - node.offsetWidth, window.innerWidth - node.offsetWidth - 8),
      );
      const top =
        anchor.bottom + gap + node.offsetHeight <= window.innerHeight - 8
          ? anchor.bottom + gap
          : Math.max(8, anchor.top - node.offsetHeight - gap);
      node.style.left = `${left - bounds.left}px`;
      node.style.top = `${top - bounds.top}px`;
      node.style.right = 'auto';
    };
    position();
    const scroll = (event: Event) => {
      // Focusing a menu item can finish a pending scroll into view. Reposition
      // rather than dismissing the menu during that keyboard interaction.
      if (!node.contains(event.target as Node)) position();
    };
    const resize = () => close();
    navigation.addEventListener('scroll', scroll, true);
    window.addEventListener('resize', resize);
    return {
      destroy() {
        navigation.removeEventListener('scroll', scroll, true);
        window.removeEventListener('resize', resize);
        node.remove();
      },
    };
  }
  function keydown(event: KeyboardEvent) {
    if (!open || !contains(event.target)) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      const items = [...(menu?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])];
      const index = items.indexOf(document.activeElement as HTMLButtonElement);
      const next =
        event.key === 'Home'
          ? 0
          : event.key === 'End'
            ? items.length - 1
            : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
      items[next]?.focus();
    } else if (event.key === 'Tab') {
      // Resume the normal tab order at the trigger, including for portalled rows.
      close(true);
    }
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !contains(event.target)) close();
  }}
/>
<div
  class="conversation-actions"
  class:row-actions={row}
  class:open
  bind:this={container}
  onfocusout={focusout}
>
  <button
    class="icon-button actions-trigger"
    bind:this={trigger}
    type="button"
    aria-label={label}
    title={label}
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={toggle}
    onkeydown={(event) => {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        if (!open)
          void toggle().then(() => {
            if (event.key === 'ArrowUp')
              menu?.querySelector<HTMLButtonElement>('[role="menuitem"]:last-child')?.focus();
          });
      } else keydown(event);
    }}><Icon name="more" /></button
  >
  {#if open}
    <div
      class="conversation-menu"
      class:row-menu={row}
      role="menu"
      tabindex="-1"
      aria-label={label}
      use:placeMenu
      onkeydown={keydown}
      onfocusout={focusout}
    >
      {#if !pending}
        <button role="menuitem" onclick={() => choose('rename')}>Rename</button>
        <button role="menuitem" onclick={() => choose('pin')}
          >{conversation.pinned ? 'Unpin' : 'Pin'}</button
        >
        <button role="menuitem" onclick={() => choose('archive')}
          >{conversation.archived ? 'Restore' : 'Archive'}</button
        >
        <button role="menuitem" onclick={() => choose('move')}>Move to folder…</button>
      {/if}
      <button class="danger-text" role="menuitem" onclick={() => choose('delete')}
        >{pending ? 'Discard unsaved chat' : 'Delete conversation'}</button
      >
    </div>
  {/if}
</div>
