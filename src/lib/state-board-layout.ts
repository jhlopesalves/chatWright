import type { StateBoardExplainer } from './explainers';
import { effectiveItem } from './explainers';
import { labelLines } from './diagram-layout';

/** Fixed lane order and stable item slots keep state changes spatially stable.
 * Routes and coordinates belong to the renderer, never the persisted grammar. */
export function stateBoardLayout(spec: StateBoardExplainer, index: number) {
  const laneWidth = 228,
    gap = 100,
    inset = 16,
    top = 66;
  const step = spec.steps[index];
  const positioned = spec.lanes.flatMap((lane, column) => {
    let y = top;
    return lane.items.map((base) => {
      const label = labelLines(base.label, 23).slice(0, 3);
      // Reserve the largest detail height across snapshots to avoid layout jumps.
      const detailLines = Math.max(
        0,
        ...[
          base.detail,
          ...spec.steps.map((s) => s.itemOverrides.find((o) => o.id === base.id)?.detail),
        ].map((d) => Math.min(3, d ? labelLines(d, 25).length : 0)),
      );
      const height = 32 + label.length * 18 + (detailLines ? detailLines * 16 + 8 : 0);
      const item = effectiveItem(base, step.itemOverrides);
      const hidden = step.itemOverrides.find((o) => o.id === base.id)?.hidden === true;
      const result = {
        item,
        hidden,
        x: column * (laneWidth + gap) + inset,
        y,
        width: laneWidth - 2 * inset,
        height,
        label,
        detail: item.detail ? labelLines(item.detail, 25).slice(0, 3) : [],
      };
      y += height + 24;
      return result;
    });
  });
  const height = Math.max(220, ...positioned.map((p) => p.y + p.height + 24));
  const byId = new Map(positioned.map((p) => [p.item.id, p]));
  const occurrences = new Map<string, number>();
  const connections = step.connections.flatMap((edge) => {
    const identity = JSON.stringify([edge.fromId, edge.toId, edge.label ?? null]);
    const duplicate = occurrences.get(identity) ?? 0;
    occurrences.set(identity, duplicate + 1);
    const id = `${identity}:${duplicate}`;
    const from = byId.get(edge.fromId)!,
      to = byId.get(edge.toId)!;
    if (from.hidden || to.hidden) return [];
    const crossLane = from.x !== to.x,
      forward = to.x > from.x;
    const x1 = crossLane && forward ? from.x + from.width : from.x;
    const x2 = crossLane && !forward ? to.x + to.width : to.x;
    const y1 = from.y + from.height / 2,
      y2 = to.y + to.height / 2;
    // Routing must not change just because an unrelated edge was reordered.
    const route = [...id].reduce((hash, char) => (hash + char.charCodeAt(0)) % 3, 0);
    const gutter = from.x - 8 - route * 3;
    const path = crossLane
      ? `M${x1},${y1} C${(x1 + x2) / 2},${y1} ${(x1 + x2) / 2},${y2} ${x2},${y2}`
      : `M${x1},${y1} C${gutter},${y1} ${gutter},${y2 - 18} ${x2},${y2 - 18} L${x2},${y2}`;
    const key = JSON.stringify([id, path, edge.role ?? 'neutral']);
    return [
      {
        id,
        key,
        edge,
        path,
        labelX: crossLane ? (x1 + x2) / 2 : gutter,
        labelY: (y1 + y2) / 2 - 8,
      },
    ];
  });
  return {
    width: spec.lanes.length * (laneWidth + gap) - gap,
    height,
    laneWidth,
    gap,
    positioned,
    connections,
  };
}
