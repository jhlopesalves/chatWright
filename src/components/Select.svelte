<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';

  export let label: string;
  export let value: string;
  export let options: { value: string; label: string }[];
  export let onChange: (value: string) => void;
  export let disabled = false;
  export let describedby: string | undefined = undefined;
  export let id = `select-${crypto.randomUUID()}`;
  export let labelHidden = false;
  let open = false;
  let active = 0;
  let trigger: HTMLButtonElement;
  let listbox: HTMLDivElement | undefined;
  let typed = '';
  let typedAt = 0;
  $: selected = options.find((option) => option.value === value);
  $: if (disabled) open = false;

  function close(restore = true) {
    open = false;
    typed = '';
    if (restore) trigger?.focus();
  }
  function highlight(index: number) {
    active = Math.max(0, Math.min(options.length - 1, index));
    void tick().then(() => listbox?.children[active]?.scrollIntoView?.({ block: 'nearest' }));
  }
  function show(
    index = Math.max(
      0,
      options.findIndex((option) => option.value === value),
    ),
  ) {
    if (disabled || !options.length) return;
    open = true;
    highlight(index);
  }
  function choose(index: number) {
    const option = options[index];
    if (!option || disabled) return;
    value = option.value;
    close();
    onChange(value);
  }
  function contains(target: EventTarget | null) {
    return target instanceof Node && (trigger?.contains(target) || listbox?.contains(target));
  }
  function keydown(event: KeyboardEvent) {
    if (disabled || !options.length || event.isComposing) return;
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === 'Tab' && open) {
      // Commit at the trigger and let Tab (and the dialog trap) continue normally.
      choose(active);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (open) choose(active);
      else show();
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      if (event.key === 'Home') show(0);
      else if (event.key === 'End') show(options.length - 1);
      else if (!open) show();
      else highlight(active + (event.key === 'ArrowDown' ? 1 : -1));
    } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      const character = event.key.toLocaleLowerCase();
      typed = Date.now() - typedAt < 500 ? typed + character : character;
      typedAt = Date.now();
      const repeated = [...typed].every((letter) => letter === character);
      const prefix = repeated ? character : typed;
      const start = repeated ? active + 1 : active;
      const index = options.findIndex((_, offset) =>
        options[(start + offset) % options.length].label.toLocaleLowerCase().startsWith(prefix),
      );
      if (index >= 0) show((start + index) % options.length);
    }
  }
  function placeListbox(node: HTMLDivElement) {
    listbox = node;
    // Stay within the dialog's inert/focus boundary, outside its scrolling body.
    const host = trigger.closest('.dialog, .navigation') ?? document.body;
    host.append(node);
    const position = () => {
      const anchor = trigger.getBoundingClientRect();
      // A mobile navigation drawer is transformed, establishing its own fixed origin.
      const origin =
        host instanceof HTMLElement && getComputedStyle(host).transform !== 'none'
          ? host.getBoundingClientRect()
          : { left: 0, top: 0 };
      const edge = 8;
      const gap = 4;
      const width = Math.min(anchor.width, window.innerWidth - edge * 2);
      node.style.width = `${width}px`;
      const below = window.innerHeight - anchor.bottom - gap - edge;
      const above = anchor.top - gap - edge;
      const upwards = below < Math.min(node.scrollHeight, 240) && above > below;
      node.style.maxHeight = `${Math.max(0, Math.min(240, upwards ? above : below))}px`;
      const left = Math.max(edge, Math.min(anchor.left, window.innerWidth - width - edge));
      node.style.left = `${left - origin.left}px`;
      node.style.top = `${(upwards ? anchor.top - gap - node.offsetHeight : anchor.bottom + gap) - origin.top}px`;
    };
    position();
    const scroll = (event: Event) => {
      if (!node.contains(event.target as Node)) position();
    };
    window.addEventListener('resize', position);
    document.addEventListener('scroll', scroll, true);
    return {
      destroy() {
        window.removeEventListener('resize', position);
        document.removeEventListener('scroll', scroll, true);
        listbox = undefined;
        node.remove();
      },
    };
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !contains(event.target)) {
      close();
      // Blank dialog/backdrop space must not steal focus after dismissal.
      // An actual outside control still receives its ordinary pointer focus.
      if (!(
        event.target instanceof Element &&
        event.target.closest(
          'button, input, textarea, label, a[href], summary, [tabindex]:not([tabindex="-1"])',
        )
      ))
        event.preventDefault();
    }
  }}
/>
<div class="app-select">
  <label for={id} id={`${id}-label`} class:sr-only={labelHidden}>{label}</label>
  <button
    bind:this={trigger}
    {id}
    type="button"
    class="select-trigger"
    role="combobox"
    aria-labelledby={`${id}-label`}
    aria-describedby={describedby}
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-controls={`${id}-listbox`}
    aria-activedescendant={open ? `${id}-option-${active}` : undefined}
    {disabled}
    onclick={() => (open ? close() : show())}
    onkeydown={keydown}
    onblur={() => close(false)}
    ><span>{selected?.label ?? value}</span><Icon name="down" size={15} /></button
  >
  {#if open}
    <div
      id={`${id}-listbox`}
      class="select-listbox"
      role="listbox"
      aria-labelledby={`${id}-label`}
      use:placeListbox
    >
      {#each options as option, index (option.value)}
        <div
          id={`${id}-option-${index}`}
          role="option"
          tabindex="-1"
          aria-selected={option.value === value}
          class:active={index === active}
          onpointerdown={(event) => event.preventDefault()}
          onpointermove={() => (active = index)}
          onclick={() => choose(index)}
          onkeydown={keydown}
        >
          {option.label}
        </div>
      {/each}
    </div>
  {/if}
</div>
