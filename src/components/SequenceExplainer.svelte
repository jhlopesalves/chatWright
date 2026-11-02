<script lang="ts">
  import type { SequenceExplainer } from '../lib/explainers';
  import { sequenceState } from '../lib/explainers';
  export let spec: SequenceExplainer;
  export let current: number;
  let inspected: string | null = null;
  $: items = sequenceState(spec, current);
  $: step = spec.steps[current];
  $: inspection = items.find((i) => i.id === inspected);
  $: pointerRows = Math.max(...spec.steps.map((s) => s.pointers.length));
  $: rangeRows = Math.max(...spec.steps.map((s) => s.ranges.length));
  const position = (id: string) => spec.items.findIndex((i) => i.id === id) + 1;
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (The local horizontal scroll region needs keyboard access.) -->
<div
  class="sequence-viewport"
  tabindex="0"
  role="region"
  aria-label={`${spec.title} sequence; scroll horizontally if needed`}
>
  <div
    class="sequence-grid"
    style:grid-template-columns={`repeat(${items.length}, minmax(88px, 1fr))`}
  >
    {#each Array(pointerRows) as _, row}
      {@const pointer = step.pointers[row]}
      <div class="sequence-pointer-row" style:grid-row={row + 1}>
        {#if pointer}<div
            class="sequence-pointer visual-role"
            data-role={pointer.role ?? 'neutral'}
            data-target={pointer.targetId}
            style:grid-column="1 / -1"
            style:width={`${100 / items.length}%`}
            style:transform={`translateX(${(position(pointer.targetId) - 1) * 100}%)`}
            title={pointer.label}
          >
            <span>{pointer.label}</span><span class="pointer-shaft" aria-hidden="true">↓</span>
          </div>{/if}
      </div>
    {/each}
    {#each items as item, index (item.id)}
      <div
        class="sequence-slot"
        class:in-range={item.ranges.length > 0}
        style:grid-column={index + 1}
        style:grid-row={pointerRows + 1}
      >
        <span
          class="sequence-index"
          title={item.indexLabel ?? undefined}
          aria-label={item.indexLabel != null ? `Index ${item.indexLabel}` : undefined}
          >{item.indexLabel ?? ''}</span
        >
        <button
          type="button"
          class="sequence-cell visual-role"
          data-role={item.role}
          data-item-id={item.id}
          aria-pressed={inspected === item.id}
          aria-label={`${item.indexLabel != null ? `Index ${item.indexLabel}: ` : ''}${item.label}, ${item.role}${item.ranges.length ? ', in range' : ''}`}
          onfocus={() => (inspected = item.id)}
          onclick={() => (inspected = item.id)}
        >
          <span>{item.label}</span>
          <span class="sequence-state-marker" aria-hidden="true"
            >{item.role === 'active' ? '▲' : item.role === 'selected' ? '◆' : ''}</span
          >
        </button>
      </div>
    {/each}
    {#each Array(rangeRows) as _, row}
      {@const range = step.ranges[row]}
      <div class="sequence-range-row" style:grid-row={pointerRows + 2 + row}>
        {#if range}<div
            class="sequence-range visual-role"
            data-role={range.role ?? 'range'}
            data-start={range.startId}
            data-end={range.endId}
            style:grid-column={`${position(range.startId)} / ${position(range.endId) + 1}`}
            title={range.label ?? 'Inclusive range'}
          >
            <span>{range.label ?? 'Inclusive range'}</span>
          </div>{/if}
      </div>
    {/each}
  </div>
</div>
<div class="sequence-inspection">
  {#if inspection}<p>
      <strong
        >{inspection.indexLabel != null
          ? `Index ${inspection.indexLabel} · `
          : ''}{inspection.label}</strong
      >
      <span class="visual-role-label">{inspection.role}</span>{#if inspection.detail}<span
          >{inspection.detail}</span
        >{/if}
    </p>
  {:else}<p>Choose a cell to inspect its index, value and state.</p>{/if}
</div>
