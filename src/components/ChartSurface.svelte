<script lang="ts">
  import type { ChartSpec } from '../lib/surfaces';
  import { chartLayout, formatValue, pieSlices, seriesColour } from '../lib/chart-layout';
  export let spec: ChartSpec;
  export let id: string;
  let active = '';
  $: layout = chartLayout(spec);
  $: slices = spec.type === 'pie' ? pieSlices(spec) : [];
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (A scroll region needs keyboard access.) -->
<div
  class="chart-viewport"
  tabindex="0"
  role="region"
  aria-label={`${spec.title} chart; scroll horizontally if needed`}
>
  <svg
    class="native-chart"
    viewBox="0 0 720 310"
    role="group"
    aria-labelledby={`${id}-chart-title`}
    aria-describedby={`${id}-chart-description`}
  >
    <title id={`${id}-chart-title`}>{spec.title}</title>
    <desc id={`${id}-chart-description`}
      >{spec.description ??
        `${spec.type} chart. Focus a data point for its value, or open the data table below.`}</desc
    >
    {#if spec.type === 'pie'}
      {#each slices as slice}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Data points expose their values on focus.) -->
        <path
          d={slice.path}
          fill={seriesColour(slice.index)}
          class="chart-mark pie-slice"
          tabindex="0"
          role="img"
          aria-label={slice.label}
          onfocus={() => (active = slice.label)}
          onpointerenter={() => (active = slice.label)}><title>{slice.label}</title></path
        >
      {/each}
    {:else}
      {#each layout.ticks as tick}<line
          class="chart-grid"
          x1={layout.left}
          x2={layout.right}
          y1={tick.y}
          y2={tick.y}
        /><text class="chart-axis" x={layout.left - 10} y={tick.y + 4} text-anchor="end"
          >{tick.label}</text
        >{/each}
      {#if spec.type === 'line'}{#each layout.paths as path, index}<path
            d={path}
            class="chart-line"
            stroke={seriesColour(index)}
            stroke-dasharray={index % 3 === 1 ? '7 3' : index % 3 === 2 ? '2 3' : undefined}
          />{/each}{/if}
      {#each layout.points as points, si}{#each points as point}
          {#if spec.type === 'bar'}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (Data points expose their values on focus.) -->
            <rect
              class="chart-mark"
              x={point.x - (spec.series.length / 2 - si) * layout.barWidth}
              y={Math.min(point.y, layout.zero)}
              width={layout.barWidth}
              height={Math.max(1, Math.abs(point.y - layout.zero))}
              fill={seriesColour(si)}
              tabindex="0"
              role="img"
              aria-label={point.label}
              onfocus={() => (active = point.label)}
              onpointerenter={() => (active = point.label)}><title>{point.label}</title></rect
            >
          {:else}<!-- svelte-ignore a11y_no_noninteractive_tabindex (Data points expose their values on focus.) -->
            <circle
              class="chart-mark"
              cx={point.x}
              cy={point.y}
              r={spec.type === 'scatter' ? 5 : 4}
              fill={seriesColour(si)}
              tabindex="0"
              role="img"
              aria-label={point.label}
              onfocus={() => (active = point.label)}
              onpointerenter={() => (active = point.label)}><title>{point.label}</title></circle
            >{/if}
        {/each}{/each}
      {#each spec.data as row, index}{#if spec.data.length <= 8 || index % Math.ceil(spec.data.length / 6) === 0}<text
            class="chart-axis"
            x={layout.x(index)}
            y="273"
            text-anchor="middle"
            ><title>{String(row.x)}</title>{String(row.x).length > 16
              ? `${String(row.x).slice(0, 15)}…`
              : typeof row.x === 'number'
                ? formatValue(row.x)
                : row.x}</text
          >{/if}{/each}
      {#if spec.xLabel}<text class="chart-axis" x="380" y="300" text-anchor="middle"
          >{spec.xLabel}</text
        >{/if}
    {/if}
  </svg>
</div>
<ul class="chart-legend" aria-label="Chart legend">
  {#if spec.type === 'pie'}{#each slices as slice}<li>
        <span style:background={seriesColour(slice.index)} aria-hidden="true"></span>{slice.label}
      </li>{/each}
  {:else}{#each spec.series as series, index}<li>
        <span style:background={seriesColour(index)} aria-hidden="true"></span>{series.label}
      </li>{/each}{/if}
</ul>
<p class="chart-value" aria-live="polite">
  {active || 'Focus or hover over a data point to read its value.'}
</p>
<details class="surface-data">
  <summary>Data table</summary
  ><!-- svelte-ignore a11y_no_noninteractive_tabindex (A scroll region needs keyboard access.) -->
  <div class="surface-table-scroll" tabindex="0" role="region" aria-label={`${spec.title} data`}>
    <table>
      <caption>{spec.title}</caption><thead
        ><tr
          ><th scope="col">{spec.xLabel || 'Category / x'}</th>{#each spec.series as series}<th
              scope="col">{series.label}</th
            >{/each}</tr
        ></thead
      ><tbody
        >{#each spec.data as row}<tr
            ><th scope="row">{row.x}</th>{#each row.values as value, index}<td
                >{value === null
                  ? 'Missing'
                  : formatValue(value, spec.series[index].valueFormat)}</td
              >{/each}</tr
          >{/each}</tbody
      >
    </table>
  </div>
</details>
