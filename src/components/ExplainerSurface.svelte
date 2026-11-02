<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import type { ExplainerSpec } from '../lib/explainers';
  import { explainerDescription } from '../lib/explainers';
  import SequenceExplainer from './SequenceExplainer.svelte';
  import StateBoardExplainer from './StateBoardExplainer.svelte';
  import Icon from './Icon.svelte';
  export let spec: ExplainerSpec;
  let element: HTMLDivElement;
  let current = 0,
    playing = false,
    inView = true;
  let timer: ReturnType<typeof setInterval> | undefined;
  $: if (spec) reset();
  $: steps = spec.type === 'comparison' ? [] : spec.steps;
  $: description = explainerDescription(spec, current);
  function pause() {
    if (timer !== undefined) clearInterval(timer);
    timer = undefined;
    playing = false;
  }
  function reset() {
    pause();
    current = 0;
    const viewport = element?.querySelector<HTMLElement>('.sequence-viewport');
    if (viewport) viewport.scrollLeft = 0;
    void revealActive();
  }
  async function move(index: number) {
    pause();
    current = Math.max(0, Math.min(steps.length - 1, index));
    await revealActive();
  }
  async function revealActive() {
    await tick();
    // Scroll only the local sequence viewport, never the conversation/page.
    const cell = element?.querySelector<HTMLElement>(
      '.sequence-cell[data-role="active"], .sequence-cell[data-role="selected"]',
    );
    const viewport = element?.querySelector<HTMLElement>('.sequence-viewport');
    if (!cell || !viewport) return;
    const a = cell.getBoundingClientRect(),
      b = viewport.getBoundingClientRect();
    const delta =
      a.left < b.left ? a.left - b.left - 12 : a.right > b.right ? a.right - b.right + 12 : 0;
    if (!delta) return;
    // Animate short advances only. Large jumps and reduced motion stay immediate.
    const behavior =
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ||
      Math.abs(delta) > viewport.clientWidth / 2
        ? 'instant'
        : 'smooth';
    viewport.scrollTo({ left: viewport.scrollLeft + delta, behavior });
  }
  function play() {
    if (playing) {
      pause();
      return;
    }
    if (!inView || document.hidden || current >= steps.length - 1) return;
    playing = true;
    timer = setInterval(() => {
      if (!inView || document.hidden) {
        pause();
        return;
      }
      current++;
      if (current >= steps.length - 1) pause();
      void revealActive();
    }, 1200);
  }
  onMount(() => {
    if (typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(([entry]) => {
      inView = entry.isIntersecting;
      if (!inView) pause();
    });
    observer.observe(element);
    return () => observer.disconnect();
  });
  onDestroy(pause);
</script>

<svelte:document
  onvisibilitychange={() => {
    if (document.hidden) pause();
  }}
/>
<div class="explainer" bind:this={element}>
  {#if spec.type === 'sequence'}
    <SequenceExplainer {spec} {current} />
  {:else if spec.type === 'state_board'}
    <StateBoardExplainer {spec} {current} />
  {:else}
    <div class="explainer-comparison">
      {#each spec.panels as panel (panel.id)}
        <section class="comparison-panel" aria-label={panel.title}>
          <h4>{panel.title}</h4>
          {#if panel.description}<p>{panel.description}</p>{/if}
          <ul>
            {#each panel.items as item (item.id)}
              <li class="visual-role comparison-item" data-role={item.role ?? 'neutral'}>
                <strong>{item.label}</strong>
                {#if item.detail}<p>{item.detail}</p>{/if}
                {#if item.role && item.role !== 'neutral'}<span class="visual-role-label"
                    >{item.role}</span
                  >{/if}
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    </div>
  {/if}
  {#if steps.length}
    <div class="explainer-step" aria-live="polite" aria-atomic="true">
      <span class="explainer-step-count">Step {current + 1} of {steps.length}</span>
      <h4>{steps[current].title}</h4>
      {#if steps[current].explanation}<p>{steps[current].explanation}</p>{/if}
    </div>
    {#if steps.length > 1}
      <div class="explainer-controls" role="group" aria-label="Explanation steps">
        <div class="explainer-transport">
          <button
            class="explainer-direction"
            type="button"
            aria-label="Previous"
            title="Previous step"
            disabled={current === 0}
            onclick={() => move(current - 1)}
            ><Icon name="back" size={15} /><span>Previous</span></button
          >
          <button
            class="explainer-play"
            type="button"
            disabled={current === steps.length - 1}
            onclick={play}
            aria-pressed={playing}
            ><Icon name={playing ? 'pause' : 'play'} size={15} /><span
              >{playing ? 'Pause' : 'Play'}</span
            ></button
          >
          <button
            class="explainer-direction"
            type="button"
            aria-label="Next"
            title="Next step"
            disabled={current === steps.length - 1}
            onclick={() => move(current + 1)}
            ><span>Next</span><Icon name="forward" size={15} /></button
          >
        </div>
        <button class="explainer-reset" type="button" onclick={reset}
          ><Icon name="retry" size={14} /><span>Reset</span></button
        >
      </div>
    {/if}
  {/if}
  <details class="surface-data explainer-description">
    <summary>Text description</summary>
    <ol>
      {#each description as line}<li>{line}</li>{/each}
    </ol>
  </details>
</div>
