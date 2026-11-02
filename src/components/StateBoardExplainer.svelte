<script lang="ts">
  import type { StateBoardExplainer } from '../lib/explainers';
  import { stateBoardLayout } from '../lib/state-board-layout';
  import { labelLines } from '../lib/diagram-layout';
  import { inspectionStates } from '../lib/explainer-motion';
  import { horizontalViewport } from '../lib/horizontal-viewport';
  export let spec: StateBoardExplainer;
  export let current: number;
  export let previous: number | null = null;
  export let revision = 0;
  const prefix = `board-${crypto.randomUUID()}`;
  let hovered: string | null = null;
  let focused: string | null = null;
  $: inspectionCopies = inspectionStates(
    spec.lanes.flatMap((lane) => lane.items),
    spec.steps,
  );
  $: layout = stateBoardLayout(spec, current);
  $: before = previous === null ? null : stateBoardLayout(spec, previous);
  $: oldItems = new Map(before?.positioned.map((entry) => [entry.item.id, entry]) ?? []);
  $: oldEdges = new Set(before?.connections.map((connection) => connection.key) ?? []);
  $: newEdges = new Set(layout.connections.map((connection) => connection.key));
  $: outgoing = before?.connections.filter((connection) => !newEdges.has(connection.key)) ?? [];
  $: changed = new Set(
    layout.positioned
      .filter((entry) => {
        const old = oldItems.get(entry.item.id);
        if (!old) return false;
        const membership = (board: typeof layout) =>
          board.connections
            .filter((c) => c.edge.fromId === entry.item.id || c.edge.toId === entry.item.id)
            .map((c) => c.key)
            .sort()
            .join('|');
        return (
          old.item.role !== entry.item.role ||
          old.item.detail !== entry.item.detail ||
          old.hidden !== entry.hidden ||
          (before && membership(before) !== membership(layout))
        );
      })
      .map((entry) => entry.item.id),
  );
  $: inspected =
    [focused, hovered].find((id) => layout.positioned.some((e) => e.item.id === id && !e.hidden)) ??
    null;
  $: neighbours = new Set(
    inspected
      ? [
          inspected,
          ...layout.connections.flatMap(({ edge }) =>
            edge.fromId === inspected ? [edge.toId] : edge.toId === inspected ? [edge.fromId] : [],
          ),
        ]
      : [],
  );
  $: inspection = layout.positioned.find((entry) => entry.item.id === inspected);
  function interactive(entry: (typeof layout.positioned)[number]) {
    return (
      !entry.hidden &&
      (entry.item.detail ||
        layout.connections.some(
          ({ edge }) => edge.fromId === entry.item.id || edge.toId === entry.item.id,
        ))
    );
  }
</script>

<div
  class="state-board-viewport"
  use:horizontalViewport
  role="region"
  aria-label={`${spec.title} state board`}
>
  <svg
    class="state-board"
    viewBox={`0 0 ${layout.width} ${layout.height}`}
    style:min-width={`${layout.width}px`}
    role="group"
    aria-label={`${spec.title}, step ${current + 1}. Focus an item to inspect its connections. Text description below includes all items and connections.`}
  >
    <defs>
      {#each ['neutral', 'active', 'selected', 'range', 'source', 'target', 'success', 'warning', 'muted'] as role}
        <marker
          id={`${prefix}-${role}`}
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="7"
          markerHeight="7"
          orient="auto-start-reverse"
        >
          <path d="M0 0L10 5L0 10Z" class="visual-role board-arrow" data-role={role} />
        </marker>
      {/each}
    </defs>
    {#each spec.lanes as lane, index (lane.id)}
      <rect
        class="state-lane"
        x={index * (layout.laneWidth + layout.gap)}
        y="0"
        width={layout.laneWidth}
        height={layout.height}
        rx="10"
      />
      <text class="state-lane-title" x={index * (layout.laneWidth + layout.gap) + 16} y="26">
        <title>{lane.label}</title>{#each labelLines(lane.label, 24).slice(0, 2) as line, n}<tspan
            x={index * (layout.laneWidth + layout.gap) + 16}
            dy={n ? 18 : 0}>{line}</tspan
          >{/each}
      </text>
    {/each}
    {#each [...layout.connections, ...outgoing] as connection (connection.key)}
      {@const retiring = !newEdges.has(connection.key)}
      {@const touching = connection.edge.fromId === inspected || connection.edge.toId === inspected}
      <g
        class="state-edge"
        class:is-muted={!!inspected && !touching}
        class:is-connected={!!inspected && touching}
      >
        <g
          class="visual-role state-edge-copy"
          data-role={connection.edge.role ?? 'neutral'}
          data-edge-id={connection.id}
          class:motion-exit={retiring}
          class:motion-enter={!!before && !retiring && !oldEdges.has(connection.key)}
          aria-hidden={retiring}
        >
          <path
            class="state-connection"
            data-from={connection.edge.fromId}
            data-to={connection.edge.toId}
            d={connection.path}
            marker-end={`url(#${prefix}-${connection.edge.role ?? 'neutral'})`}
          >
            <title>{connection.edge.label ?? 'Connection'}</title>
          </path>
          {#if connection.edge.label}<text
              class="state-connection-label"
              x={connection.labelX}
              y={connection.labelY}
              text-anchor="middle"
            >
              <title>{connection.edge.label}</title>{connection.edge.label.length > 14
                ? `${connection.edge.label.slice(0, 13)}…`
                : connection.edge.label}
            </text>{/if}
        </g>
      </g>
    {/each}
    {#each layout.positioned as entry (entry.item.id)}
      {@const old = oldItems.get(entry.item.id)}
      {@const detailChanged = !!old && old.item.detail !== entry.item.detail}
      {@const roleChanged = !!old && old.item.role !== entry.item.role}
      <g class="state-item-position" style:transform={`translate(${entry.x}px, ${entry.y}px)`}>
        <!-- The item and its layout slot survive every step. Only transient
             text/rings are keyed; scaling is local to this translated wrapper. -->
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (conditional button semantics expose local relationship inspection only for informative items) -->
        <g
          class="visual-role state-item"
          data-role={entry.item.role}
          data-item-id={entry.item.id}
          class:is-hidden={entry.hidden}
          class:is-muted={!!inspected && !neighbours.has(entry.item.id)}
          class:is-connected={!!inspected && neighbours.has(entry.item.id)}
          aria-hidden={entry.hidden}
          role={interactive(entry) ? 'button' : 'group'}
          aria-pressed={interactive(entry) ? inspected === entry.item.id : undefined}
          tabindex={interactive(entry) ? 0 : undefined}
          aria-label={`${entry.item.label}, ${entry.item.role}${entry.item.detail ? `: ${entry.item.detail}` : ''}${layout.connections.some((c) => c.edge.fromId === entry.item.id || c.edge.toId === entry.item.id) ? '. Focus to inspect connected items.' : ''}`}
          onmouseenter={() => {
            hovered = entry.item.id;
          }}
          onmouseleave={() => {
            hovered = null;
          }}
          onfocus={() => {
            focused = entry.item.id;
          }}
          onblur={() => {
            focused = null;
          }}
          onclick={() => {
            focused = entry.item.id;
          }}
          onkeydown={(event) => {
            if (event.key === 'Enter' || event.key === ' ') {
              event.preventDefault();
              focused = entry.item.id;
            }
            if (event.key === 'Escape') {
              hovered = null;
              focused = null;
            }
          }}
        >
          <title
            >{entry.item.label} ({entry.item.role}){entry.item.detail
              ? `: ${entry.item.detail}`
              : ''}</title
          >
          <rect
            class="state-item-box"
            x="0"
            y="0"
            width={entry.width}
            height={entry.height}
            rx="6"
          />
          {#if changed.has(entry.item.id)}
            {#key revision}<rect
                class="state-change-ring"
                aria-hidden="true"
                x="-3"
                y="-3"
                width={entry.width + 6}
                height={entry.height + 6}
                rx="8"
              />{/key}
          {/if}
          <text class="state-item-label"
            >{#each entry.label as line, index}<tspan x="12" y={24 + index * 18}>{line}</tspan
              >{/each}</text
          >
          {#if detailChanged}
            {#key revision}<text class="state-item-detail motion-exit" aria-hidden="true">
                {#each old?.detail ?? [] as line, index}<tspan
                    x="12"
                    y={24 + entry.label.length * 18 + 8 + index * 16}>{line}</tspan
                  >{/each}
              </text>{/key}
          {/if}
          {#key entry.item.detail}<text
              class="state-item-detail"
              class:motion-enter={detailChanged}
            >
              {#each entry.detail as line, index}<tspan
                  x="12"
                  y={24 + entry.label.length * 18 + 8 + index * 16}>{line}</tspan
                >{/each}
            </text>{/key}
          {#if roleChanged}
            {#key revision}<text
                class="state-role-label motion-exit"
                aria-hidden="true"
                x={entry.width - 10}
                y={entry.height - 8}
                text-anchor="end">{old?.item.role !== 'neutral' ? old?.item.role : ''}</text
              >{/key}
          {/if}
          {#key entry.item.role}<text
              class="state-role-label"
              class:motion-enter={roleChanged}
              x={entry.width - 10}
              y={entry.height - 8}
              text-anchor="end">{entry.item.role !== 'neutral' ? entry.item.role : ''}</text
            >{/key}
        </g>
      </g>
    {/each}
  </svg>
</div>
<div class="state-board-inspection" aria-live="polite" aria-atomic="true">
  <div class="inspection-reserve" aria-hidden="true">
    <p>Focus or point to an item to inspect its details and connections.</p>
    {#each inspectionCopies as item}
      <p>
        <strong>{item.label}</strong> · {item.role}{#if item.detail}: {item.detail}{/if}
      </p>
    {/each}
  </div>
  <p class="inspection-copy">
    {#if inspection}<strong>{inspection.item.label}</strong> · {inspection.item
        .role}{#if inspection.item.detail}: {inspection.item.detail}{/if}
    {:else}Focus or point to an item to inspect its details and connections.{/if}
  </p>
</div>
