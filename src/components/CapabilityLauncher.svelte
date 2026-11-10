<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  import type { Model, RequestMode, WebMode } from '../lib/types';
  import { supportsModes } from '../lib/request-modes';
  import { supportsWeb } from '../lib/web';
  export let modes: RequestMode[] = [];
  export let webMode: WebMode = 'off';
  export let model: Model | undefined = undefined;
  export let disabled = false;
  export let capabilitiesDisabled = false;
  export let onFiles: () => void;
  export let onModesChange: (modes: RequestMode[]) => void;
  export let onWebChange: (mode: WebMode) => void;
  let open = false;
  let trigger: HTMLButtonElement;
  let menu: HTMLDivElement;
  const id = `capabilities-${crypto.randomUUID()}`;
  const modeOptions: {
    mode: RequestMode;
    label: string;
    description: string;
    icon: 'book' | 'chart';
  }[] = [
    {
      mode: 'study',
      label: 'Study',
      description: 'Practise, reason and get feedback',
      icon: 'book',
    },
    {
      mode: 'visual',
      label: 'Visual',
      description: 'Explain with charts and diagrams',
      icon: 'chart',
    },
  ];
  $: modeAvailable = supportsModes(model);
  $: webAvailable = supportsWeb(model);
  $: if (disabled && open) close(true);
  function close(restore = false) {
    open = false;
    if (restore) trigger?.focus();
  }
  function contains(target: EventTarget | null) {
    return target instanceof Node && (trigger?.contains(target) || menu?.contains(target));
  }
  async function show(last = false) {
    if (disabled) return;
    open = true;
    await tick();
    const items = menu?.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]');
    items?.[last ? items.length - 1 : 0]?.focus();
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
      const items = [...menu.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]')];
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
  function chooseMode(mode: RequestMode) {
    if (!modeAvailable || capabilitiesDisabled) return;
    onModesChange(modes.includes(mode) ? modes.filter((m) => m !== mode) : [...modes, mode]);
    close(true);
  }
  function placeMenu(node: HTMLDivElement) {
    const bounds = trigger.getBoundingClientRect();
    node.style.left = `${Math.max(8, Math.min(bounds.left, window.innerWidth - node.offsetWidth - 8))}px`;
    node.style.top = `${Math.max(8, bounds.top - node.offsetHeight - 6)}px`;
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !contains(event.target)) close();
  }}
  onresize={() => {
    // Moving focus from the Android keyboard to this menu resizes the WebView.
    // Keep the user's menu open and anchor it to the composer's new position.
    if (open && menu) placeMenu(menu);
  }}
/>
<div
  class="capability-launcher"
  onfocusout={(event) => {
    if (event.relatedTarget && !contains(event.relatedTarget)) close();
  }}
>
  <button
    bind:this={trigger}
    class="icon-button capability-trigger"
    type="button"
    aria-label="Add files or choose a mode"
    title="Add files or choose a mode"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={id}
    {disabled}
    onclick={() => (open ? close(true) : show())}
    onkeydown={keydown}><Icon name="plus" /></button
  >
  {#if open}
    <div
      bind:this={menu}
      {id}
      class="conversation-menu capability-menu"
      role="menu"
      aria-label="Composer capabilities"
      tabindex="-1"
      use:placeMenu
      onkeydown={keydown}
    >
      <div role="group" aria-label="Add">
        <p class="capability-section">Add</p>
        <button
          type="button"
          role="menuitem"
          onclick={() => {
            close(true);
            onFiles();
          }}
          ><span class="capability-symbol"><Icon name="paperclip" size={19} /></span><span
            class="capability-copy"
            ><strong>Add files</strong><small>Documents, data, code and images</small></span
          ></button
        >
      </div>
      <div role="group" aria-label="Modes">
        <p class="capability-section">Modes</p>
        {#each modeOptions as { mode, label, description, icon }}
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={modes.includes(mode)}
            aria-disabled={!modeAvailable || capabilitiesDisabled}
            aria-describedby={`${id}-${mode}`}
            onclick={() => chooseMode(mode)}
            ><span class="capability-symbol"><Icon name={icon} size={19} /></span><span
              class="capability-copy"
              ><strong>{label}</strong><small id={`${id}-${mode}`}
                >{!modeAvailable
                  ? 'Requires a model with verified tool support'
                  : capabilitiesDisabled
                    ? 'Available after this response'
                    : description}</small
              ></span
            ><span class="capability-selected" class:chosen={modes.includes(mode)}
              ><Icon name="check" size={16} /></span
            ></button
          >
        {/each}
      </div>
      <div role="group" aria-label="Tools">
        <p class="capability-section">Tools</p>
        <button
          type="button"
          role="menuitemcheckbox"
          aria-checked={webMode === 'auto'}
          aria-disabled={!webAvailable || capabilitiesDisabled}
          aria-describedby={`${id}-web`}
          onclick={() => {
            if (webAvailable && !capabilitiesDisabled) {
              onWebChange(webMode === 'auto' ? 'off' : 'auto');
              close(true);
            }
          }}
          ><span class="capability-symbol"><Icon name="globe" size={19} /></span><span
            class="capability-copy"
            ><strong>Web</strong><small id={`${id}-web`}
              >{!webAvailable
                ? 'Web is unavailable for this model'
                : capabilitiesDisabled
                  ? 'Available after this response'
                  : 'Find current information online'}</small
            ></span
          ><span class="capability-selected" class:chosen={webMode === 'auto'}
            ><Icon name="check" size={16} /></span
          ></button
        >
      </div>
    </div>
  {/if}
</div>
