import type { DiagramEdge, DiagramNode } from './surfaces';
export function labelLines(label: string, length = 22): string[] {
  const words = label.split(/\s+/),
    lines: string[] = [];
  let line = '';
  for (const word of words) {
    const characters = [...word];
    for (let offset = 0; offset < characters.length; offset += length) {
      const part = characters.slice(offset, offset + length).join('');
      if (line && [...line].length + [...part].length + 1 > length) {
        lines.push(line);
        line = '';
      }
      line += (line ? ' ' : '') + part;
    }
  }
  if (line) lines.push(line);
  return lines;
}
/** Collapse strongly connected components before assigning layers. Flow cycles
 * therefore terminate deterministically; hierarchy validation happens earlier. */
export function diagramLayout(
  nodes: DiagramNode[],
  edges: DiagramEdge[],
  type: 'flow' | 'hierarchy' = 'flow',
) {
  // Leave more room for sibling branches and edge labels in a hierarchy.
  const columnWidth = type === 'hierarchy' ? 248 : 220;
  const rowGap = type === 'hierarchy' ? 72 : 48;
  const indices = new Map<string, number>(),
    low = new Map<string, number>(),
    stack: string[] = [],
    active = new Set<string>(),
    groups: string[][] = [];
  let next = 0;
  function visit(id: string) {
    indices.set(id, next);
    low.set(id, next++);
    stack.push(id);
    active.add(id);
    for (const edge of edges.filter((e) => e.from === id)) {
      if (!indices.has(edge.to)) {
        visit(edge.to);
        low.set(id, Math.min(low.get(id)!, low.get(edge.to)!));
      } else if (active.has(edge.to)) low.set(id, Math.min(low.get(id)!, indices.get(edge.to)!));
    }
    if (low.get(id) === indices.get(id)) {
      const group: string[] = [];
      let member: string;
      do {
        member = stack.pop()!;
        active.delete(member);
        group.push(member);
      } while (member !== id);
      groups.push(group);
    }
  }
  nodes.forEach((node) => {
    if (!indices.has(node.id)) visit(node.id);
  });
  const membership = new Map(groups.flatMap((group, i) => group.map((id) => [id, i] as const)));
  const ranks = new Map<number, number>();
  function rank(group: number): number {
    if (ranks.has(group)) return ranks.get(group)!;
    const parents = edges
      .filter((e) => membership.get(e.to) === group && membership.get(e.from) !== group)
      .map((e) => membership.get(e.from)!);
    const value = parents.length
      ? Math.max(...parents.map((parent) => rank(parent) + groups[parent].length))
      : 0;
    ranks.set(group, value);
    return value;
  }
  groups.forEach((_, i) => rank(i));
  const levels = new Map<number, DiagramNode[]>();
  nodes.forEach((node) => {
    const group = membership.get(node.id)!;
    const members = nodes.filter((n) => membership.get(n.id) === group);
    const level = ranks.get(group)! + members.findIndex((n) => n.id === node.id);
    levels.set(level, [...(levels.get(level) ?? []), node]);
  });
  const width = Math.max(
    360,
    Math.min(4, Math.max(...[...levels.values()].map((l) => l.length))) * columnWidth + 40,
  );
  const positioned: {
    node: DiagramNode;
    x: number;
    y: number;
    width: number;
    height: number;
    lines: string[];
  }[] = [];
  let y = 40;
  for (const [, level] of [...levels].sort(([a], [b]) => a - b)) {
    const columns = Math.min(4, level.length),
      height = Math.max(64, ...level.map((n) => labelLines(n.label).length * 18 + 24));
    level.forEach((node, i) =>
      positioned.push({
        node,
        x:
          (width - columns * columnWidth) / 2 +
          (i % columns) * columnWidth +
          (columnWidth - 200) / 2,
        y: y + Math.floor(i / columns) * (height + rowGap),
        width: 200,
        height,
        lines: labelLines(node.label),
      }),
    );
    y += Math.ceil(level.length / columns) * (height + rowGap) + 8;
  }
  const byId = new Map(positioned.map((n) => [n.node.id, n]));
  const connections = edges.map((edge) => {
    const from = byId.get(edge.from)!,
      to = byId.get(edge.to)!;
    const x1 = from.x + from.width / 2,
      y1 = from.y + from.height,
      x2 = to.x + to.width / 2,
      y2 = to.y;
    const backwards = y2 <= y1;
    const gutter = Math.min(width - 6, Math.max(from.x + from.width, to.x + to.width) + 18);
    const path = backwards
      ? `M${from.x + from.width},${from.y + from.height / 2} C${gutter},${from.y + from.height / 2} ${gutter},${to.y - 20} ${x2},${to.y - 20} L${x2},${y2}`
      : `M${x1},${y1} C${x1},${(y1 + y2) / 2} ${x2},${(y1 + y2) / 2} ${x2},${y2}`;
    return {
      edge,
      path,
      labelX: backwards ? gutter - 6 : (x1 + x2) / 2,
      labelY: backwards ? to.y - 25 : (y1 + y2) / 2 - 5,
    };
  });
  return { width, height: y, positioned, connections };
}
