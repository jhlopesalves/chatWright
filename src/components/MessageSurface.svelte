<script lang="ts">
  import { onMount } from 'svelte';
  import type { MessageSurface } from '../lib/surfaces';
  import { parseSurface } from '../lib/surfaces';
  import ChartSurface from './ChartSurface.svelte';
  import DiagramSurface from './DiagramSurface.svelte';
  import ExplainerSurface from './ExplainerSurface.svelte';
  import LearningActivitySurface from './LearningActivitySurface.svelte';
  export let surface: MessageSurface;
  export let disabled = false;
  export let onAnswer: (id: string, content: string) => Promise<boolean>;
  let element: HTMLElement;
  let visible = typeof IntersectionObserver === 'undefined';
  $: parsed = parseSurface(surface);
  onMount(() => {
    if (visible) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          visible = true;
          observer.disconnect();
        }
      },
      { rootMargin: '400px' },
    );
    observer.observe(element);
    return () => observer.disconnect();
  });
</script>

<section
  bind:this={element}
  class="message-surface"
  class:surface-reading={'invalid' in parsed ||
    parsed.kind === 'learning_activity' ||
    (parsed.kind === 'explainer' &&
      parsed.payload.type === 'state_board' &&
      parsed.payload.lanes.length <= 2) ||
    (parsed.kind === 'chart' && (parsed.payload.type === 'bar' || parsed.payload.type === 'pie')) ||
    (parsed.kind === 'diagram' && parsed.payload.type === 'timeline')}
  class:surface-deferred={!visible}
  aria-label={'invalid' in parsed ? 'Unavailable response surface' : parsed.payload.title}
>
  {#if 'invalid' in parsed}<p class="hint">
      This {parsed.kind === 'learning_activity'
        ? 'learning activity'
        : parsed.kind === 'explainer'
          ? 'visual explanation'
          : parsed.kind} could not be displayed.
    </p>
  {:else}<h3>{parsed.payload.title}</h3>
    {#if parsed.kind !== 'learning_activity' && parsed.payload.description}<p
        class="surface-description"
      >
        {parsed.payload.description}
      </p>{/if}
    {#if visible}{#if parsed.kind === 'chart'}<ChartSurface
          spec={parsed.payload}
          id={parsed.id}
        />{:else if parsed.kind === 'diagram'}<DiagramSurface
          spec={parsed.payload}
          id={parsed.id}
        />{:else if parsed.kind === 'explainer'}<ExplainerSurface
          spec={parsed.payload}
        />{:else}<LearningActivitySurface
          spec={parsed.payload}
          id={parsed.id}
          {disabled}
          {onAnswer}
        />{/if}{/if}
  {/if}
</section>
