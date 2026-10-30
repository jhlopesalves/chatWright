<script lang="ts">
  import { tick } from 'svelte';
  import Dialog from './Dialog.svelte';
  export let onClose: () => void;
  export let onExecute: (id: string) => void;
  export let chatAvailable = false;
  export let webAvailable = false;
  let query = '';
  let active = 0;
  const commands = [
    { id: 'new', label: 'New chat', shortcut: 'Ctrl/Cmd+N' },
    { id: 'search', label: 'Search conversations and messages', shortcut: 'Ctrl/Cmd+Shift+F' },
    { id: 'sidebar', label: 'Toggle sidebar', shortcut: 'Ctrl/Cmd+B' },
    { id: 'composer', label: 'Focus composer', shortcut: '' },
    { id: 'web', label: 'Toggle Web Off/Auto', shortcut: '' },
    { id: 'model', label: 'Choose model', shortcut: '' },
    { id: 'settings', label: 'Open Settings', shortcut: '' },
    { id: 'usage', label: 'Open Usage', shortcut: '' },
  ];
  $: available = commands.filter(
    (c) =>
      (chatAvailable || !['composer', 'web', 'model'].includes(c.id)) &&
      (webAvailable || c.id !== 'web') &&
      c.label.toLowerCase().includes(query.toLowerCase()),
  );
  $: if (query) active = 0;
  async function execute(id: string) {
    onClose();
    await tick();
    onExecute(id);
  }
  function keydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (['ArrowDown', 'ArrowUp'].includes(e.key)) {
      e.preventDefault();
      active =
        (active + (e.key === 'ArrowDown' ? 1 : -1) + available.length) % (available.length || 1);
    } else if (e.key === 'Enter' && available[active]) {
      e.preventDefault();
      void execute(available[active].id);
    }
  }
</script>

<Dialog title="Commands" {onClose}>
  <label
    >Search commands<input
      bind:value={query}
      onkeydown={keydown}
      placeholder="Type a command…"
      aria-describedby="command-shortcut"
      role="combobox"
      aria-expanded="true"
      aria-autocomplete="list"
      aria-controls="command-results"
      aria-activedescendant={available[active] ? `command-${available[active].id}` : undefined}
    /></label
  >
  <small id="command-shortcut" class="hint">Ctrl/Cmd+K · Arrow keys to choose · Enter to run</small>
  <div class="command-results" id="command-results" role="listbox" aria-label="Available commands">
    {#each available as item, index (item.id)}<button
        class:active={index === active}
        id={`command-${item.id}`}
        role="option"
        aria-selected={index === active}
        tabindex="-1"
        type="button"
        onfocus={() => (active = index)}
        onclick={() => execute(item.id)}
        onkeydown={keydown}><span>{item.label}</span><kbd>{item.shortcut}</kbd></button
      >{:else}<p class="muted">No matching commands.</p>{/each}
  </div>
</Dialog>
