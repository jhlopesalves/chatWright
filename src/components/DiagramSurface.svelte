<script lang="ts">
  import type { DiagramSpec } from '../lib/surfaces';
  import { diagramLayout } from '../lib/diagram-layout';
  export let spec: DiagramSpec;
  export let id: string;
  // Persisted identities never participate in SVG URL syntax.
  const markerId = `diagram-arrow-${crypto.randomUUID()}`;
  $: layout = spec.type === 'timeline' ? null : diagramLayout(spec.nodes, spec.edges);
  $: events = spec.type === 'timeline' ? [...spec.events].sort((a, b) => a.order - b.order) : [];
</script>

{#if spec.type === 'timeline'}
  <ol class="native-timeline" aria-label={spec.title}>
    {#each events as event}<li>
        <strong>{event.label}</strong>{#if event.detail}<p>{event.detail}</p>{/if}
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
        ><marker
          id={markerId}
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="7"
          markerHeight="7"
          orient="auto-start-reverse"><path d="M0 0L10 5L0 10Z" class="diagram-arrow" /></marker
        ></defs
      >
      {#each layout.connections as connection}<path
          d={connection.path}
          class="diagram-edge"
          marker-end={`url(#${markerId})`}
        />{#if connection.edge.label}<text
            class="diagram-edge-label"
            x={connection.labelX}
            y={connection.labelY}
            text-anchor="middle"
            ><title>{connection.edge.label}</title>{connection.edge.label.length > 26
              ? `${connection.edge.label.slice(0, 25)}…`
              : connection.edge.label}</text
          >{/if}{/each}
      {#each layout.positioned as item}<g
          ><title
            >{item.node.label}{item.node.description ? ` — ${item.node.description}` : ''}</title
          ><rect
            class="diagram-node"
            x={item.x}
            y={item.y}
            width={item.width}
            height={item.height}
            rx="6"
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
          <strong>{node.label}</strong>{node.description ? ` — ${node.description}` : ''}
        </li>{/each}
    </ul>
    {#if spec.edges.length}<ul aria-label="Connections">
        {#each spec.edges as edge}<li>
            {spec.nodes.find((n) => n.id === edge.from)?.label} → {spec.nodes.find(
              (n) => n.id === edge.to,
            )?.label}{edge.label ? ` — ${edge.label}` : ''}
          </li>{/each}
      </ul>{/if}
  </details>
{/if}
