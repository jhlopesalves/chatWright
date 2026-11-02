<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import type { ExplainerSpec } from '../lib/explainers';
  import { explainerDescription } from '../lib/explainers';
  import { explainerTiming } from '../lib/explainer-motion';
  import SequenceExplainer from './SequenceExplainer.svelte';
  import StateBoardExplainer from './StateBoardExplainer.svelte';
  import Icon from './Icon.svelte';
  export let spec: ExplainerSpec;
  let element: HTMLDivElement;
  let current = 0,
    playing = false,
    inView = true;
  let previous: number | null = null;
  let revision = 0;
  let reduced = false,
    hidden = false,
    destroyed = false;
  let timing = { settle: 0, rest: 0 };
  let timer: ReturnType<typeof setTimeout> | undefined;
  let transitionTimer: ReturnType<typeof setTimeout> | undefined;
  $: if (spec) initialise();
  $: motionEnabled = !reduced && !hidden && inView;
  $: if (!motionEnabled) settle();
  $: steps = spec.type === 'comparison' ? [] : spec.steps;
  $: description = explainerDescription(spec, current);
  function pause() {
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
    playing = false;
  }
  function settle() {
    if (transitionTimer !== undefined) clearTimeout(transitionTimer);
    transitionTimer = undefined;
    previous = null;
  }
  function initialise() {
    pause();
    settle();
    current = 0;
    revision++;
    if (element) void revealActive();
  }
  function change(index: number) {
    const target = Math.max(0, Math.min(steps.length - 1, index));
    if (target === current) return;
    settle();
    previous = motionEnabled && timing.settle ? current : null;
    current = target;
    revision++;
    if (previous !== null) transitionTimer = setTimeout(settle, timing.settle);
    void revealActive();
  }
  function reset() {
    pause();
    change(0);
    const viewport = element?.querySelector<HTMLElement>('.sequence-viewport');
    if (viewport) viewport.scrollLeft = 0;
  }
  function move(index: number) {
    pause();
    change(index);
  }
  async function revealActive() {
    const requested = revision;
    await tick();
    if (destroyed || requested !== revision) return;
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
    schedule();
  }
  function schedule() {
    // One timeout per resting state. Even Play pressed mid-transition gets a
    // full settle + reading interval; ticks cannot accumulate or overlap.
    timer = setTimeout(() => {
      timer = undefined;
      if (!inView || document.hidden) {
        pause();
        return;
      }
      change(current + 1);
      if (current >= steps.length - 1) pause();
      else schedule();
    }, timing.settle + timing.rest);
  }
  onMount(() => {
    timing = explainerTiming(element);
    void revealActive();
    hidden = document.hidden;
    const media = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    const preference = () => {
      reduced = media?.matches ?? false;
    };
    preference();
    media?.addEventListener('change', preference);
    const observer =
      typeof IntersectionObserver === 'undefined'
        ? null
        : new IntersectionObserver(([entry]) => {
            inView = entry.isIntersecting;
            if (!inView) {
              pause();
              settle();
            }
          });
    observer?.observe(element);
    return () => {
      observer?.disconnect();
      media?.removeEventListener('change', preference);
    };
  });
  onDestroy(() => {
    destroyed = true;
    pause();
    settle();
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    hidden = document.hidden;
    if (hidden) {
      pause();
      settle();
    }
  }}
/>
<div class="explainer" data-motion={motionEnabled ? 'on' : 'off'} bind:this={element}>
  {#key spec}
    {#if spec.type === 'sequence'}
      <SequenceExplainer {spec} {current} {previous} />
    {:else if spec.type === 'state_board'}
      <StateBoardExplainer {spec} {current} {previous} {revision} />
    {:else}
      <div class="explainer-comparison">
        {#each spec.panels as panel (panel.id)}
          <section class="comparison-panel" aria-label={panel.title}>
            <h4>{panel.title}</h4>
            {#if panel.description}<p>{panel.description}</p>{/if}
            <ul>
              {#each panel.items as item (item.id)}
                <!-- svelte-ignore a11y_no_noninteractive_tabindex (focus gives keyboard readers the same entry emphasis as hover) -->
                <li
                  class="visual-role comparison-item"
                  data-role={item.role ?? 'neutral'}
                  tabindex={item.detail ? 0 : undefined}
                  aria-label={item.detail ? `${item.label}: ${item.detail}` : undefined}
                >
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
  {/key}
  {#if steps.length}
    <div class="explainer-step" aria-live="polite" aria-atomic="true">
      {#key revision}<div class="explainer-step-copy" class:motion-enter={previous !== null}>
          <span class="explainer-step-count">Step {current + 1} of {steps.length}</span>
          <h4>{steps[current].title}</h4>
          {#if steps[current].explanation}<p>{steps[current].explanation}</p>{/if}
        </div>{/key}
      <!-- Invisible copies reserve the tallest step at the current width. -->
      <div class="explainer-step-reserve" aria-hidden="true">
        {#each steps as step}
          <div>
            <span class="explainer-step-count">Step</span>
            <h4>{step.title}</h4>
            {#if step.explanation}<p>{step.explanation}</p>{/if}
          </div>
        {/each}
      </div>
      {#if previous !== null}
        {#key revision}<div class="explainer-step-copy motion-exit" aria-hidden="true">
            <span class="explainer-step-count">Step {previous + 1} of {steps.length}</span>
            <h4>{steps[previous].title}</h4>
            {#if steps[previous].explanation}<p>{steps[previous].explanation}</p>{/if}
          </div>{/key}
      {/if}
    </div>
    {#if steps.length > 1}
      {#if steps.length <= 10}
        <div class="explainer-progress" role="group" aria-label="Jump to step">
          {#each steps as step, index}
            <button
              type="button"
              aria-label={`Go to step ${index + 1}: ${step.title}`}
              aria-current={index === current ? 'step' : undefined}
              onclick={() => move(index)}>{index + 1}</button
            >
          {/each}
        </div>
      {:else}
        <label class="explainer-progress-track"
          >Step {current + 1} of {steps.length}
          <input
            type="range"
            min="1"
            max={steps.length}
            value={current + 1}
            aria-label="Explanation step"
            aria-valuetext={`Step ${current + 1}: ${steps[current].title}`}
            oninput={(event) => move(Number(event.currentTarget.value) - 1)}
          />
        </label>
      {/if}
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
            ><span class="explainer-play-content" class:is-hidden={playing} aria-hidden={playing}
              ><Icon name="play" size={15} /><span>Play</span></span
            >
            <span class="explainer-play-content" class:is-hidden={!playing} aria-hidden={!playing}
              ><Icon name="pause" size={15} /><span>Pause</span></span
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
