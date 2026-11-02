import type { ChartSpec, ValueFormat } from './surfaces';
export const seriesColour = (index: number): string => `var(--series-${(index % 6) + 1})`;
export function formatValue(value: number, format: ValueFormat = 'raw'): string {
  if (format === 'raw') return String(value);
  if (format === 'percent')
    return new Intl.NumberFormat(undefined, { style: 'percent', maximumFractionDigits: 2 }).format(
      value,
    );
  if (Math.abs(value) >= 1e9 || (value !== 0 && Math.abs(value) < 0.0001))
    return value.toExponential(2);
  return new Intl.NumberFormat(undefined, {
    maximumFractionDigits: format === 'integer' ? 0 : 3,
    notation: format === 'compact' ? 'compact' : 'standard',
  }).format(value);
}
/** Normalise before subtraction: finite JSON numbers can still overflow a raw
 * max-minus-min range. Coordinates stay finite even near Number.MAX_VALUE. */
export function chartLayout(spec: ChartSpec) {
  const left = 80,
    right = 680,
    top = 20,
    bottom = 250;
  const values = spec.data.flatMap((row) => row.values.filter((n): n is number => n !== null));
  const amplitude = Math.max(...values.map(Math.abs)) || 1;
  const scaled = values.map((v) => v / amplitude);
  let min = Math.min(...scaled),
    max = Math.max(...scaled);
  if (spec.type === 'bar') {
    min = Math.min(0, min);
    max = Math.max(0, max);
  }
  if (min === max) {
    min -= 0.5;
    max += 0.5;
  }
  const y = (value: number) => bottom - ((value / amplitude - min) / (max - min)) * (bottom - top);
  const numeric = spec.type !== 'bar' && spec.data.every((row) => typeof row.x === 'number');
  const xs = spec.data.map((row, i) => (numeric ? (row.x as number) : i));
  const xa = Math.max(...xs.map(Math.abs)) || 1;
  const xmin = Math.min(...xs.map((v) => v / xa)),
    xmax = Math.max(...xs.map((v) => v / xa));
  const x = (index: number) =>
    numeric
      ? left + (xmax === xmin ? 0.5 : (xs[index] / xa - xmin) / (xmax - xmin)) * (right - left)
      : left + ((index + 0.5) / spec.data.length) * (right - left);
  const ticks = Array.from({ length: 5 }, (_, i) => {
    const ratio = i / 4;
    return {
      y: bottom - ratio * (bottom - top),
      label: formatValue(
        Math.max(
          -Number.MAX_VALUE,
          Math.min(Number.MAX_VALUE, (min + ratio * (max - min)) * amplitude),
        ),
        spec.series.every((series) => series.valueFormat === 'percent') ? 'percent' : 'compact',
      ),
    };
  });
  const points = spec.series.map((series, si) =>
    spec.data.flatMap((row, ri) =>
      row.values[si] === null
        ? []
        : [
            {
              x: x(ri),
              y: y(row.values[si]!),
              value: row.values[si]!,
              row: ri,
              series: si,
              label: `${row.x} · ${series.label}: ${formatValue(row.values[si]!, series.valueFormat)}`,
            },
          ],
    ),
  );
  const paths = spec.series.map((_, si) => {
    let path = '',
      gap = true;
    spec.data.forEach((row, ri) => {
      const value = row.values[si];
      if (value === null) gap = true;
      else {
        path += `${gap ? 'M' : 'L'}${x(ri)},${y(value)} `;
        gap = false;
      }
    });
    return path;
  });
  return {
    left,
    right,
    top,
    bottom,
    x,
    y,
    ticks,
    points,
    paths,
    zero: y(0),
    barWidth: ((right - left) / spec.data.length / spec.series.length) * 0.8,
  };
}
export function pieSlices(spec: ChartSpec) {
  const total = spec.data.reduce((sum, row) => sum + row.values[0]!, 0);
  let angle = -Math.PI / 2;
  return spec.data.map((row, index) => {
    const start = angle,
      span = (row.values[0]! / total) * 2 * Math.PI;
    angle += span;
    const x = (a: number) => 350 + 100 * Math.cos(a),
      y = (a: number) => 130 + 100 * Math.sin(a);
    // A full circle needs two arcs; a coincident endpoint has no SVG arc.
    const path =
      span >= 2 * Math.PI - 1e-10
        ? 'M350,30 A100,100 0 1,1 350,230 A100,100 0 1,1 350,30 Z'
        : `M350,130 L${x(start)},${y(start)} A100,100 0 ${span > Math.PI ? 1 : 0},1 ${x(angle)},${y(angle)} Z`;
    return {
      path,
      index,
      label: `${row.x}: ${formatValue(row.values[0]!, spec.series[0].valueFormat)} (${formatValue(row.values[0]! / total, 'percent')})`,
    };
  });
}
