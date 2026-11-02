<script lang="ts">
  import type { DiagramSpec } from '../lib/surfaces';
  import { diagramLayout } from '../lib/diagram-layout';
  import { visualRoles } from '../lib/visual-roles';
  export let spec: DiagramSpec;
  export let id: string;
  // Persisted identities never participate in SVG URL syntax.
  const markerId = `diagram-arrow-${crypto.randomUUID()}`;
  $: layout = spec.type === 'timeline' ? null : diagramLayout(spec.nodes, spec.edges, spec.type);
  $: events = spec.type === 'timeline' ? [...spec.events].sort((a, b) => a.order - b.order) : [];
</script>

{#if spec.type === 'timeline'}
  <ol class="native-timeline" aria-label={spec.title}>
    {#each events as event}<li class="visual-role" data-role={event.role ?? 'neutral'}>
        <strong>{event.label}</strong>{#if event.detail}<p>{event.detail}</p>{/if}
        {#if event.role && event.role !== 'neutral'}<span class="visual-role-label"
            >{event.role}</span
          >{/if}
      </li>{/each}
  </ol>
{:else if layout}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (A scroll region needs keyboard access.) -->
  <div
    class="diagram-viewport"
    tabindex="0"
    role="region"
    aria-label={`${spec.title} diagram; scroll if needed`}
  >
    <svg
      class="native-diagram"
      viewBox={`0 0 ${layout.width} ${layout.height}`}
      style:min-width={`${Math.min(layout.width, 700)}px`}
      style:max-width={`${layout.width}px`}
      role="img"
      aria-labelledby={`${id}-diagram-title`}
    >
      <title id={`${id}-diagram-title`}>{spec.title}</title>
      <defs
        >{#each visualRoles as role}<marker
            id={`${markerId}-${role}`}
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
            ><path d="M0 0L10 5L0 10Z" class="visual-role diagram-arrow" data-role={role} /></marker
          >{/each}</defs
      >
      {#each layout.connections as connection}<path
          d={connection.path}
          class="visual-role diagram-edge"
          data-role={connection.edge.role ?? 'neutral'}
          marker-end={`url(#${markerId}-${connection.edge.role ?? 'neutral'})`}
        />{#if connection.edge.label}<text
            class="visual-role diagram-edge-label"
            data-role={connection.edge.role ?? 'neutral'}
            x={connection.labelX}
            y={connection.labelY}
            text-anchor="middle"
            ><title>{connection.edge.label}</title>{connection.edge.label.length > 26
              ? `${connection.edge.label.slice(0, 25)}…`
              : connection.edge.label}</text
          >{/if}{/each}
      {#each layout.positioned as item}<g
          class="visual-role"
          data-role={item.node.role ?? 'neutral'}
          ><title
            >{item.node.label}{item.node.description ? ` — ${item.node.description}` : ''} ({item
              .node.role ?? 'neutral'})</title
          ><rect
            class="diagram-node"
            x={item.x}
            y={item.y}
            width={item.width}
            height={item.height}
            rx={item.node.role === 'selected' ? 0 : 6}
          /><text class="diagram-node-label" text-anchor="middle"
            >{#each item.lines as line, index}<tspan
                x={item.x + item.width / 2}
                y={item.y + (item.height - item.lines.length * 18) / 2 + 14 + index * 18}
                >{line}</tspan
              >{/each}</text
          ></g
        >{/each}
    </svg>
  </div>
  <details class="surface-data">
    <summary>Text description</summary>
    <ul>
      {#each spec.nodes as node}<li>
          <strong>{node.label}</strong>{node.description ? ` — ${node.description}` : ''} ({node.role ??
            'neutral'})
        </li>{/each}
    </ul>
    {#if spec.edges.length}<ul aria-label="Connections">
        {#each spec.edges as edge}<li>
            {spec.nodes.find((n) => n.id === edge.from)?.label} → {spec.nodes.find(
              (n) => n.id === edge.to,
            )?.label}{edge.label ? ` — ${edge.label}` : ''} ({edge.role ?? 'neutral'})
          </li>{/each}
      </ul>{/if}
  </details>
{/if}
