import { fields, text, optional, identifier, list } from './surface-validation';
import { isVisualRole, type VisualRole } from './visual-roles';

interface ExplainerBase {
  title: string;
  description?: string | null;
}
export interface VisualItem {
  id: string;
  label: string;
  detail?: string | null;
  role?: VisualRole | null;
}
export interface SequenceItem extends VisualItem {
  indexLabel?: string | null;
}
export interface SequencePointer {
  label: string;
  targetId: string;
  role?: VisualRole | null;
}
export interface SequenceRange {
  startId: string;
  endId: string;
  label?: string | null;
  role?: VisualRole | null;
}
export interface ItemOverride {
  id: string;
  role?: VisualRole | null;
  detail?: string | null;
}
interface ExplainerStep {
  title: string;
  explanation?: string | null;
}
export interface SequenceStep extends ExplainerStep {
  itemOverrides: ItemOverride[];
  pointers: SequencePointer[];
  ranges: SequenceRange[];
}
export interface SequenceExplainer extends ExplainerBase {
  type: 'sequence';
  items: SequenceItem[];
  steps: SequenceStep[];
}
export interface ComparisonPanel extends ExplainerBase {
  id: string;
  items: VisualItem[];
}
export interface ComparisonExplainer extends ExplainerBase {
  type: 'comparison';
  panels: ComparisonPanel[];
}
export interface StateLane {
  id: string;
  label: string;
  items: VisualItem[];
}
export interface StateConnection {
  fromId: string;
  toId: string;
  label?: string | null;
  role?: VisualRole | null;
}
export interface StateOverride extends ItemOverride {
  hidden?: boolean | null;
}
export interface StateStep extends ExplainerStep {
  itemOverrides: StateOverride[];
  connections: StateConnection[];
}
export interface StateBoardExplainer extends ExplainerBase {
  type: 'state_board';
  lanes: StateLane[];
  steps: StateStep[];
}
export type ExplainerSpec = SequenceExplainer | ComparisonExplainer | StateBoardExplainer;

const base = (v: { title?: unknown; description?: unknown }) =>
  text(v.title, 160) && optional(v.description, 1000);
function item(v: unknown, indexed = false): v is SequenceItem {
  return (
    fields(v, ['id', 'label', 'detail', 'role', ...(indexed ? ['indexLabel'] : [])]) &&
    identifier(v.id) &&
    text(v.label, 200) &&
    optional(v.detail, 500) &&
    isVisualRole(v.role) &&
    (!indexed || optional(v.indexLabel, 80))
  );
}
function unique(ids: string[]): boolean {
  return new Set(ids).size === ids.length;
}
function overrides(v: unknown, ids: Set<string>, board = false): boolean {
  return (
    list(v, 0, ids.size) &&
    v.every(
      (change) =>
        fields(change, ['id', 'role', 'detail', ...(board ? ['hidden'] : [])]) &&
        typeof change.id === 'string' &&
        ids.has(change.id) &&
        isVisualRole(change.role) &&
        optional(change.detail, 500) &&
        (!board || change.hidden == null || typeof change.hidden === 'boolean'),
    ) &&
    unique((v as ItemOverride[]).map((change) => change.id))
  );
}
/** Validate at the trust boundary, including cross-references, before layout.
 * Steps are snapshots over the base, never cumulative patches. Reversed ranges
 * are rejected here and in Rust; labels do not define their visual endpoints. */
export function validateExplainer(v: unknown): v is ExplainerSpec {
  if (!fields(v, ['type', 'title', 'description', 'items', 'steps', 'panels', 'lanes']) || !base(v))
    return false;
  if (v.type === 'sequence') {
    if (
      !fields(v, ['type', 'title', 'description', 'items', 'steps']) ||
      !list(v.items, 1, 60) ||
      !v.items.every((i) => item(i, true)) ||
      !list(v.steps, 1, 40)
    )
      return false;
    const items = v.items as SequenceItem[],
      ids = new Set(items.map((i) => i.id));
    if (ids.size !== items.length) return false;
    const position = (id: string) => items.findIndex((i) => i.id === id);
    return v.steps.every(
      (step) =>
        fields(step, ['title', 'explanation', 'itemOverrides', 'pointers', 'ranges']) &&
        text(step.title, 160) &&
        optional(step.explanation, 1000) &&
        overrides(step.itemOverrides, ids) &&
        list(step.pointers, 0, 6) &&
        step.pointers.every(
          (p) =>
            fields(p, ['label', 'targetId', 'role']) &&
            text(p.label, 200) &&
            typeof p.targetId === 'string' &&
            ids.has(p.targetId) &&
            isVisualRole(p.role),
        ) &&
        list(step.ranges, 0, 6) &&
        step.ranges.every(
          (r) =>
            fields(r, ['startId', 'endId', 'label', 'role']) &&
            typeof r.startId === 'string' &&
            typeof r.endId === 'string' &&
            ids.has(r.startId) &&
            ids.has(r.endId) &&
            position(r.startId) <= position(r.endId) &&
            optional(r.label, 200) &&
            isVisualRole(r.role),
        ),
    );
  }
  if (v.type === 'comparison') {
    if (
      !fields(v, ['type', 'title', 'description', 'panels']) ||
      !list(v.panels, 2, 4) ||
      !v.panels.every(
        (p) =>
          fields(p, ['id', 'title', 'description', 'items']) &&
          identifier(p.id) &&
          base(p) &&
          list(p.items, 1, 20) &&
          p.items.every((i) => item(i)),
      )
    )
      return false;
    const panels = v.panels as ComparisonPanel[];
    return unique(panels.flatMap((p) => [p.id, ...p.items.map((i) => i.id)]));
  }
  if (v.type === 'state_board') {
    if (
      !fields(v, ['type', 'title', 'description', 'lanes', 'steps']) ||
      !list(v.lanes, 1, 6) ||
      !v.lanes.every(
        (l) =>
          fields(l, ['id', 'label', 'items']) &&
          identifier(l.id) &&
          text(l.label, 200) &&
          list(l.items, 0, 50) &&
          l.items.every((i) => item(i)),
      ) ||
      !list(v.steps, 1, 30)
    )
      return false;
    const lanes = v.lanes as StateLane[],
      items = lanes.flatMap((l) => l.items),
      ids = new Set(items.map((i) => i.id));
    if (
      !list(items, 1, 50) ||
      !unique([...lanes.map((l) => l.id), ...ids]) ||
      ids.size !== items.length
    )
      return false;
    return v.steps.every(
      (step) =>
        fields(step, ['title', 'explanation', 'itemOverrides', 'connections']) &&
        text(step.title, 160) &&
        optional(step.explanation, 1000) &&
        overrides(step.itemOverrides, ids, true) &&
        list(step.connections, 0, 50) &&
        step.connections.every(
          (c) =>
            fields(c, ['fromId', 'toId', 'label', 'role']) &&
            typeof c.fromId === 'string' &&
            typeof c.toId === 'string' &&
            ids.has(c.fromId) &&
            ids.has(c.toId) &&
            optional(c.label, 200) &&
            isVisualRole(c.role),
        ),
    );
  }
  return false;
}
/** Resolve one snapshot, preserving base values for null/absent overrides. */
export function effectiveItem<T extends VisualItem>(
  item: T,
  overrides: ItemOverride[],
): T & { role: VisualRole } {
  const change = overrides.find((o) => o.id === item.id);
  return {
    ...item,
    role: change?.role ?? item.role ?? 'neutral',
    detail: change?.detail ?? item.detail,
  };
}
export function sequenceState(spec: SequenceExplainer, index: number) {
  const step = spec.steps[index];
  return spec.items.map((item, position) => ({
    ...effectiveItem(item, step.itemOverrides),
    ranges: step.ranges.filter((range) => {
      const start = spec.items.findIndex((i) => i.id === range.startId),
        end = spec.items.findIndex((i) => i.id === range.endId);
      return position >= start && position <= end;
    }),
  }));
}
/** The same resolved data drives the visual and its expanded text alternative. */
export function explainerDescription(spec: ExplainerSpec, index: number): string[] {
  if (spec.type === 'comparison')
    return spec.panels.flatMap((p) => [
      p.title,
      ...(p.description ? [p.description] : []),
      ...p.items.map(
        (i) => `${i.label} (${i.role ?? 'neutral'})${i.detail ? `: ${i.detail}` : ''}`,
      ),
    ]);
  const step = spec.steps[index];
  const lines = [
    `Step ${index + 1} of ${spec.steps.length}: ${step.title}`,
    ...(step.explanation ? [step.explanation] : []),
  ];
  if (spec.type === 'sequence') {
    const sequenceStep = spec.steps[index];
    return [
      ...lines,
      ...sequenceState(spec, index).map(
        (i, n) =>
          `Item ${n + 1}${i.indexLabel != null ? `, index ${i.indexLabel}` : ''}: ${i.label} (${i.role})${i.detail ? `: ${i.detail}` : ''}`,
      ),
      ...sequenceStep.pointers.map(
        (p) =>
          `Pointer ${p.label} → ${spec.items.find((i) => i.id === p.targetId)?.label} (${p.role ?? 'neutral'})`,
      ),
      ...sequenceStep.ranges.map(
        (r) =>
          `Range ${r.label ?? ''}: index ${spec.items.find((i) => i.id === r.startId)?.indexLabel ?? r.startId} through ${spec.items.find((i) => i.id === r.endId)?.indexLabel ?? r.endId}, inclusive (${r.role ?? 'neutral'})`,
      ),
    ];
  }
  const boardStep = spec.steps[index],
    items = spec.lanes.flatMap((l) => l.items);
  return [
    ...lines,
    ...spec.lanes.flatMap((lane) => [
      lane.label,
      ...lane.items.map((i) => {
        const current = effectiveItem(i, boardStep.itemOverrides),
          hidden = boardStep.itemOverrides.find((o) => o.id === i.id)?.hidden;
        return `${current.label} (${hidden ? 'hidden, ' : ''}${current.role})${current.detail ? `: ${current.detail}` : ''}`;
      }),
    ]),
    ...boardStep.connections.map(
      (c) =>
        `${items.find((i) => i.id === c.fromId)?.label} → ${items.find((i) => i.id === c.toId)?.label}${c.label ? `: ${c.label}` : ''} (${c.role ?? 'neutral'})`,
    ),
  ];
}
