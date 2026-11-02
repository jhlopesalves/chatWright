<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';

  export let onNewAssistant: () => void;
  export let onNewFolder: () => void;
  const id = `navigation-add-${crypto.randomUUID()}`;
  let open = false;
  let trigger: HTMLButtonElement;
  let menu: HTMLDivElement | undefined;
  function close(restore = false) {
    open = false;
    if (restore) trigger?.focus();
  }
  async function show(last = false) {
    open = true;
    await tick();
    const items = menu?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]');
    items?.[last ? items.length - 1 : 0]?.focus();
  }
  function contains(target: EventTarget | null) {
    return target instanceof Node && (trigger?.contains(target) || menu?.contains(target));
  }
  function focusout(event: FocusEvent) {
    if (event.relatedTarget && !contains(event.relatedTarget)) close();
  }
  function choose(callback: () => void) {
    close(true);
    callback();
  }
  function keydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (event.key === 'Tab' && open) close(true);
    else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      if (!open) return void show(event.key === 'ArrowUp' || event.key === 'End');
      const items = [...(menu?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])];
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
  function placeMenu(node: HTMLDivElement) {
    menu = node;
    const navigation = trigger.closest<HTMLElement>('.navigation')!;
    navigation.append(node);
    const position = () => {
      const anchor = trigger.getBoundingClientRect();
      const bounds = navigation.getBoundingClientRect();
      const left = Math.max(8, Math.min(anchor.left, window.innerWidth - node.offsetWidth - 8));
      const top =
        anchor.bottom + 4 + node.offsetHeight <= window.innerHeight - 8
          ? anchor.bottom + 4
          : Math.max(8, anchor.top - node.offsetHeight - 4);
      node.style.left = `${left - bounds.left}px`;
      node.style.top = `${top - bounds.top}px`;
      node.style.right = 'auto';
    };
    position();
    const scroll = (event: Event) => {
      if (!node.contains(event.target as Node)) position();
    };
    const resize = () => close(true);
    navigation.addEventListener('scroll', scroll, true);
    window.addEventListener('resize', resize);
    return {
      destroy() {
        navigation.removeEventListener('scroll', scroll, true);
        window.removeEventListener('resize', resize);
        menu = undefined;
        node.remove();
      },
    };
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !contains(event.target)) close();
  }}
/>
<div class="nav-add" onfocusout={focusout}>
  <button
    bind:this={trigger}
    class="subtle"
    type="button"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={id}
    onclick={() => (open ? close(true) : show())}
    onkeydown={keydown}><Icon name="plus" size={15} />Add</button
  >
  {#if open}
    <div
      {id}
      class="conversation-menu row-menu"
      role="menu"
      tabindex="-1"
      aria-label="Add"
      use:placeMenu
      onkeydown={keydown}
      onfocusout={focusout}
    >
      <button type="button" role="menuitem" onclick={() => choose(onNewAssistant)}
        >New assistant</button
      >
      <button type="button" role="menuitem" onclick={() => choose(onNewFolder)}>New folder</button>
    </div>
  {/if}
</div>
