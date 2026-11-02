<script lang="ts">
  import type { SequenceExplainer } from '../lib/explainers';
  import { sequenceState } from '../lib/explainers';
  import { inspectionStates } from '../lib/explainer-motion';
  import { horizontalViewport } from '../lib/horizontal-viewport';
  export let spec: SequenceExplainer;
  export let current: number;
  export let previous: number | null = null;
  let inspected: string | null = null;
  $: inspectionCopies = inspectionStates(spec.items, spec.steps);
  $: items = sequenceState(spec, current);
  $: step = spec.steps[current];
  $: before = previous === null ? null : spec.steps[previous];
  $: inspection = items.find((i) => i.id === inspected);
  $: pointerRows = Math.max(...spec.steps.map((s) => s.pointers.length));
  $: rangeRows = Math.max(...spec.steps.map((s) => s.ranges.length));
  const position = (id: string) => spec.items.findIndex((i) => i.id === id) + 1;
</script>

<div
  class="sequence-viewport"
  use:horizontalViewport
  role="region"
  aria-label={`${spec.title} sequence`}
>
  <div
    class="sequence-grid"
    style:grid-template-columns={`repeat(${items.length}, minmax(88px, 1fr))`}
  >
    {#each Array(pointerRows) as _, row}
      {@const pointer = step.pointers[row] ?? before?.pointers[row]}
      <div class="sequence-pointer-row" style:grid-row={row + 1}>
        {#if pointer}<div
            class="sequence-pointer visual-role"
            class:motion-enter={!before?.pointers[row] && previous !== null}
            class:motion-exit={!step.pointers[row]}
            aria-hidden={!step.pointers[row]}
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
          <span class="sequence-state-marker marker-active" aria-hidden="true">▲</span>
          <span class="sequence-state-marker marker-selected" aria-hidden="true">◆</span>
        </button>
      </div>
    {/each}
    {#each Array(rangeRows) as _, row}
      {@const range = step.ranges[row]}
      {@const old = before?.ranges[row]}
      {@const changed = JSON.stringify(old) !== JSON.stringify(range)}
      <div class="sequence-range-row" style:grid-row={pointerRows + 2 + row}>
        {#each [range, ...(changed && old ? [old] : [])].filter(Boolean) as entry (JSON.stringify(entry))}
          <div
            class="sequence-range visual-role"
            class:motion-exit={entry !== range}
            class:motion-enter={entry === range && changed && previous !== null}
            aria-hidden={entry !== range}
            data-role={entry.role ?? 'range'}
            data-start={entry.startId}
            data-end={entry.endId}
            style:grid-row="1"
            style:grid-column={`${position(entry.startId)} / ${position(entry.endId) + 1}`}
            title={entry.label ?? 'Inclusive range'}
          >
            <span>{entry.label ?? 'Inclusive range'}</span>
          </div>
        {/each}
      </div>
    {/each}
  </div>
</div>
<div class="sequence-inspection">
  <div class="inspection-reserve" aria-hidden="true">
    <p>Choose a cell to inspect its index, value and state.</p>
    {#each inspectionCopies as item}
      <p>
        <strong>{item.indexLabel != null ? `Index ${item.indexLabel} · ` : ''}{item.label}</strong>
        <span class="visual-role-label">{item.role}</span>
        {#if item.detail}<span>{item.detail}</span>{/if}
      </p>
    {/each}
  </div>
  {#if inspection}<p class="inspection-copy">
      <strong
        >{inspection.indexLabel != null
          ? `Index ${inspection.indexLabel} · `
          : ''}{inspection.label}</strong
      >
      <span class="visual-role-label">{inspection.role}</span>{#if inspection.detail}<span
          >{inspection.detail}</span
        >{/if}
    </p>
  {:else}<p class="inspection-copy">Choose a cell to inspect its index, value and state.</p>{/if}
</div>
