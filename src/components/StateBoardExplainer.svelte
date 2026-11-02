<script lang="ts">
  import type { StateBoardExplainer } from '../lib/explainers';
  import { stateBoardLayout } from '../lib/state-board-layout';
  import { labelLines } from '../lib/diagram-layout';
  export let spec: StateBoardExplainer;
  export let current: number;
  const prefix = `board-${crypto.randomUUID()}`;
  $: layout = stateBoardLayout(spec, current);
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (The bounded board scroll region needs keyboard access.) -->
<div
  class="state-board-viewport"
  tabindex="0"
  role="region"
  aria-label={`${spec.title} state board; scroll if needed`}
>
  <svg
    class="state-board"
    viewBox={`0 0 ${layout.width} ${layout.height}`}
    style:min-width={`${layout.width}px`}
    role="img"
    aria-label={`${spec.title}, step ${current + 1}. Text description below includes all items and connections.`}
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
    {#each layout.connections as connection}
      <g class="visual-role" data-role={connection.edge.role ?? 'neutral'}>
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
    {/each}
    {#each layout.positioned as entry (entry.item.id)}
      <g
        class="visual-role state-item"
        data-role={entry.item.role}
        data-item-id={entry.item.id}
        visibility={entry.hidden ? 'hidden' : undefined}
      >
        <title
          >{entry.item.label} ({entry.item.role}){entry.item.detail
            ? `: ${entry.item.detail}`
            : ''}</title
        >
        <rect x={entry.x} y={entry.y} width={entry.width} height={entry.height} rx="6" />
        <text class="state-item-label"
          >{#each entry.label as line, index}<tspan x={entry.x + 12} y={entry.y + 24 + index * 18}
              >{line}</tspan
            >{/each}</text
        >
        <text class="state-item-detail"
          >{#each entry.detail as line, index}<tspan
              x={entry.x + 12}
              y={entry.y + 24 + entry.label.length * 18 + 8 + index * 16}>{line}</tspan
            >{/each}</text
        >
        <text
          class="state-role-label"
          x={entry.x + entry.width - 10}
          y={entry.y + entry.height - 8}
          text-anchor="end">{entry.item.role !== 'neutral' ? entry.item.role : ''}</text
        >
      </g>
    {/each}
  </svg>
</div>
