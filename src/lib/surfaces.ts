/** Semantic response data. Validate persisted/native input again before rendering. */
export type RequestMode = 'study' | 'visual';
export type ValueFormat = 'raw' | 'integer' | 'compact' | 'percent';
export interface ChartSeries {
  label: string;
  valueFormat: ValueFormat;
}
export interface ChartRow {
  x: string | number;
  values: (number | null)[];
}
interface ChartBase {
  title: string;
  description?: string | null;
  xLabel?: string | null;
  series: ChartSeries[];
  data: ChartRow[];
}
export type ChartSpec =
  (ChartBase & { type: 'bar' | 'line' | 'scatter' }) | (ChartBase & { type: 'pie' });
export interface DiagramNode {
  id: string;
  label: string;
  description?: string | null;
}
export interface DiagramEdge {
  from: string;
  to: string;
  label?: string | null;
}
export interface TimelineEvent {
  id: string;
  label: string;
  detail?: string | null;
  order: number;
}
interface DiagramBase {
  title: string;
  description?: string | null;
}
export type DiagramSpec =
  | (DiagramBase & { type: 'flow' | 'hierarchy'; nodes: DiagramNode[]; edges: DiagramEdge[] })
  | (DiagramBase & { type: 'timeline'; events: TimelineEvent[] });
interface ActivityBase {
  kind: 'question' | 'exercise' | 'checkpoint';
  title: string;
  prompt: string;
  hints: string[];
}
export type LearningActivity =
  | (ActivityBase & { answerType: 'short_text' })
  | (ActivityBase & { answerType: 'multiple_choice'; choices: { id: string; label: string }[] });
export type SurfaceKind = 'chart' | 'diagram' | 'learning_activity';
type SurfaceContent =
  | { kind: 'chart'; payload: ChartSpec }
  | { kind: 'diagram'; payload: DiagramSpec }
  | { kind: 'learning_activity'; payload: LearningActivity };
export type MessageSurface = {
  id: string;
  messageId: string;
  sequence: number;
  createdAt: string;
} & (SurfaceContent | { kind: SurfaceKind; invalid: true });
type RecordValue = Record<string, unknown>;
function record(value: unknown): value is RecordValue {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}
function fields(value: unknown, allowed: string[]): value is RecordValue {
  return record(value) && Object.keys(value).every((key) => allowed.includes(key));
}
const text = (v: unknown, max: number): v is string =>
  typeof v === 'string' && !!v.trim() && [...v].length <= max;
const optional = (v: unknown, max: number) => v == null || text(v, max);
const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const identifier = (v: unknown): v is string => text(v, 80) && /^[a-zA-Z0-9_-]+$/.test(v);
const list = (v: unknown, min: number, max: number): v is unknown[] =>
  Array.isArray(v) && v.length >= min && v.length <= max;
function chart(value: unknown): value is ChartSpec {
  if (
    !fields(value, ['type', 'title', 'description', 'xLabel', 'series', 'data']) ||
    !['bar', 'line', 'scatter', 'pie'].includes(String(value.type)) ||
    !text(value.title, 160) ||
    !optional(value.description, 1000) ||
    !optional(value.xLabel, 160) ||
    !list(value.series, 1, 6) ||
    !list(value.data, 1, 250)
  )
    return false;
  const series = value.series;
  if (
    !series.every(
      (s) =>
        fields(s, ['label', 'valueFormat']) &&
        text(s.label, 80) &&
        ['raw', 'integer', 'compact', 'percent'].includes(String(s.valueFormat)),
    ) ||
    new Set(series.map((s) => (s as RecordValue).label)).size !== series.length
  )
    return false;
  let points = 0,
    total = 0;
  for (const row of value.data) {
    if (
      !fields(row, ['x', 'values']) ||
      !(finite(row.x) || (value.type !== 'scatter' && text(row.x, 200))) ||
      !list(row.values, series.length, series.length)
    )
      return false;
    for (const n of row.values) {
      if (n !== null && !finite(n)) return false;
      if (n !== null) points++;
      if (value.type === 'pie') {
        if (!finite(n) || n < 0) return false;
        total += n;
      }
    }
  }
  return (
    points > 0 &&
    points <= 250 &&
    (value.type !== 'pie' || (series.length === 1 && total > 0 && Number.isFinite(total)))
  );
}
function diagram(value: unknown): value is DiagramSpec {
  if (!record(value) || !text(value.title, 160) || !optional(value.description, 500)) return false;
  if (value.type === 'timeline') {
    if (!fields(value, ['type', 'title', 'description', 'events']) || !list(value.events, 1, 40))
      return false;
    return (
      value.events.every(
        (e) =>
          fields(e, ['id', 'label', 'detail', 'order']) &&
          identifier(e.id) &&
          text(e.label, 160) &&
          optional(e.detail, 500) &&
          finite(e.order),
      ) && new Set(value.events.map((e) => (e as RecordValue).id)).size === value.events.length
    );
  }
  if (
    !['flow', 'hierarchy'].includes(String(value.type)) ||
    !fields(value, ['type', 'title', 'description', 'nodes', 'edges']) ||
    !list(value.nodes, 1, 40) ||
    !list(value.edges, 0, 80)
  )
    return false;
  if (
    !value.nodes.every(
      (n) =>
        fields(n, ['id', 'label', 'description']) &&
        identifier(n.id) &&
        text(n.label, 160) &&
        optional(n.description, 500),
    )
  )
    return false;
  const ids = new Set(value.nodes.map((n) => (n as DiagramNode).id));
  if (
    ids.size !== value.nodes.length ||
    !value.edges.every(
      (e) =>
        fields(e, ['from', 'to', 'label']) &&
        typeof e.from === 'string' &&
        typeof e.to === 'string' &&
        ids.has(e.from) &&
        ids.has(e.to) &&
        optional(e.label, 160),
    )
  )
    return false;
  if (value.type === 'hierarchy') {
    const edges = value.edges as DiagramEdge[];
    while (ids.size) {
      const roots = [...ids].filter((id) => !edges.some((e) => e.to === id && ids.has(e.from)));
      if (!roots.length) return false;
      roots.forEach((id) => ids.delete(id));
    }
  }
  return true;
}
function activity(value: unknown): value is LearningActivity {
  if (
    !fields(value, [
      'kind',
      'title',
      'prompt',
      'answerType',
      'hints',
      ...(record(value) && value.answerType === 'multiple_choice' ? ['choices'] : []),
    ]) ||
    !['question', 'exercise', 'checkpoint'].includes(String(value.kind)) ||
    !text(value.title, 160) ||
    !text(value.prompt, 4000) ||
    !list(value.hints, 0, 3) ||
    !value.hints.every((h) => text(h, 1000))
  )
    return false;
  if (value.answerType === 'short_text') return true;
  return (
    value.answerType === 'multiple_choice' &&
    list(value.choices, 2, 6) &&
    value.choices.every(
      (c) => fields(c, ['id', 'label']) && identifier(c.id) && text(c.label, 500),
    ) &&
    new Set(value.choices.map((c) => (c as RecordValue).id)).size === value.choices.length
  );
}
export function parseSurface(value: MessageSurface): MessageSurface {
  const invalid = {
    id: value?.id,
    messageId: value?.messageId,
    sequence: value?.sequence,
    createdAt: value?.createdAt,
    kind: value?.kind ?? 'chart',
    invalid: true,
  } as const;
  try {
    if (
      !record(value) ||
      'invalid' in value ||
      new TextEncoder().encode(JSON.stringify(value.payload)).length >
        (value.kind === 'learning_activity' ? 65536 : 262144)
    )
      return invalid;
    if (
      (value.kind === 'chart' && chart(value.payload)) ||
      (value.kind === 'diagram' && diagram(value.payload)) ||
      (value.kind === 'learning_activity' && activity(value.payload))
    )
      return value;
  } catch {
    /* A malformed local record must not break the conversation. */
  }
  return invalid;
}
export const MAX_STUDY_ANSWER_BYTES = 16 * 1024;
export function activityAnswer(activity: LearningActivity, answer: string): string | null {
  if (!answer.trim() || new TextEncoder().encode(answer).length > MAX_STUDY_ANSWER_BYTES)
    return null;
  const choice =
    activity.answerType === 'multiple_choice'
      ? activity.choices.find((c) => c.id === answer)
      : null;
  if (activity.answerType === 'multiple_choice' && !choice) return null;
  return `Answer to “${activity.title}”:\n\n${choice ? `${choice.id} — ${choice.label}` : answer.trim()}`;
}
