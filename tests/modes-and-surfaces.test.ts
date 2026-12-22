import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, fireEvent, within, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import Composer from '../src/components/Composer.svelte';
import MessageSurface from '../src/components/MessageSurface.svelte';
import LearningActivitySurface from '../src/components/LearningActivitySurface.svelte';
import {
  activityAnswer,
  parseSurface,
  type ChartSpec,
  type DiagramSpec,
  type LearningActivity,
  type MessageSurface as Surface,
} from '../src/lib/surfaces';
import { chartLayout } from '../src/lib/chart-layout';
import { diagramLayout } from '../src/lib/diagram-layout';
import { webModel } from './web-fixtures';

const chart: ChartSpec = {
  type: 'bar',
  title: 'Observed counts',
  description: null,
  xLabel: 'Condition',
  series: [{ label: 'Count', valueFormat: 'integer' }],
  data: [
    { x: 'A', values: [2] },
    { x: 'B', values: [4] },
  ],
};
const activity: LearningActivity = {
  kind: 'checkpoint',
  title: 'Ownership',
  prompt: 'Who owns the value?',
  answerType: 'short_text',
  hints: ['Follow the move.', 'Inspect the binding.'],
};
const surface = (kind: string, payload: unknown) =>
  ({
    id: 'surface',
    messageId: 'assistant',
    createdAt: '2026-11-02',
    sequence: 0,
    kind,
    payload,
  }) as Surface;
const props = () => ({
  conversationId: 'chat',
  onChange: vi.fn(),
  onSend: vi.fn(),
  onStop: vi.fn(),
  onError: vi.fn(),
  onModesChange: vi.fn(),
  onWebChange: vi.fn(),
  model: webModel,
});
beforeEach(() => vi.clearAllMocks());
afterEach(() => cleanup());
async function open(u: ReturnType<typeof userEvent.setup>) {
  await u.click(screen.getByRole('button', { name: 'Add files or choose a mode' }));
}

test('one launcher supports opening, arrows, Home/End, Escape, outside click and focus restoration', async () => {
  render(Composer, props());
  const u = userEvent.setup();
  const trigger = screen.getByRole('button', { name: 'Add files or choose a mode' });
  trigger.focus();
  await u.keyboard('{Enter}');
  expect(screen.getByRole('menu')).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: /^Add files/ }));
  await u.keyboard('{ArrowDown}');
  expect(document.activeElement).toBe(screen.getByRole('menuitemcheckbox', { name: /^Study/ }));
  await u.keyboard('{End}');
  expect(document.activeElement).toBe(screen.getByRole('menuitemcheckbox', { name: /^Web/ }));
  await u.keyboard('{Home}');
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: /^Add files/ }));
  await u.keyboard('{Escape}');
  expect(screen.queryByRole('menu')).toBeNull();
  expect(document.activeElement).toBe(trigger);
  await u.keyboard(' ');
  expect(screen.getByRole('menu')).toBeTruthy();
  await u.click(screen.getByRole('textbox', { name: 'Message' }));
  expect(screen.queryByRole('menu')).toBeNull();
  expect(screen.queryByRole('button', { name: 'Attach files' })).toBeNull();
  expect(screen.queryByRole('button', { name: /Web:/ })).toBeNull();
});
test('Add files invokes the existing picker; modes compose, survive editing/files and remove independently', async () => {
  const callbacks = props();
  render(Composer, callbacks);
  const u = userEvent.setup({ applyAccept: false });
  for (const name of ['Study', 'Visual']) {
    await open(u);
    await u.click(screen.getByRole('menuitemcheckbox', { name: new RegExp(`^${name}`) }));
  }
  expect(screen.getByRole('button', { name: 'Remove Study mode' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Remove Visual mode' })).toBeTruthy();
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'A new request');
  const picker = screen.getByLabelText('Choose attachments') as HTMLInputElement;
  const click = vi.spyOn(picker, 'click');
  await open(u);
  await u.click(screen.getByRole('menuitem', { name: /^Add files/ }));
  expect(click).toHaveBeenCalledOnce();
  expect(screen.queryByRole('menu')).toBeNull();
  await u.upload(picker, new File(['data'], 'values.csv', { type: 'text/csv' }));
  expect(screen.getByRole('button', { name: 'Remove Study mode' })).toBeTruthy();
  expect(callbacks.onChange).toHaveBeenCalled();
  await u.click(screen.getByRole('button', { name: 'Remove Study mode' }));
  expect(callbacks.onModesChange).toHaveBeenLastCalledWith(['visual']);
  expect(screen.getByRole('button', { name: 'Remove Visual mode' })).toBeTruthy();
});
test('Web selection and removal use the existing state contract alongside both modes', async () => {
  const callbacks = props();
  const view = render(Composer, { ...callbacks, modes: ['study', 'visual'] });
  const u = userEvent.setup();
  await open(u);
  await u.click(screen.getByRole('menuitemcheckbox', { name: /^Web/ }));
  expect(callbacks.onWebChange).toHaveBeenCalledWith('auto');
  await view.rerender({ webMode: 'auto' });
  expect(screen.getByRole('button', { name: 'Remove Study mode' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Remove Visual mode' })).toBeTruthy();
  await u.click(screen.getByRole('button', { name: 'Remove Web' }));
  expect(callbacks.onWebChange).toHaveBeenLastCalledWith('off');
});
test.each([null, false])(
  'unverified/unsupported tool capability disables modes (%s)',
  async (support) => {
    const callbacks = props();
    render(Composer, {
      ...callbacks,
      model: { ...webModel, metadata: { tools: { supportsFunctions: support } } },
    });
    const u = userEvent.setup();
    await open(u);
    for (const label of ['Study', 'Visual']) {
      const item = screen.getByRole('menuitemcheckbox', { name: new RegExp(`^${label}`) });
      expect(item.getAttribute('aria-disabled')).toBe('true');
      await u.click(item);
    }
    expect(callbacks.onModesChange).not.toHaveBeenCalled();
  },
);
test.each(['bar', 'line', 'scatter', 'pie'] as const)(
  'native %s chart has focus values and a table from the same spec',
  async (type) => {
    const spec = {
      ...chart,
      type,
      data: chart.data.map((r, i) => ({ ...r, x: type === 'scatter' ? i : r.x })),
    };
    const view = render(MessageSurface, { surface: surface('chart', spec), onAnswer: vi.fn() });
    const u = userEvent.setup();
    const marks = view.container.querySelectorAll<SVGElement>('.chart-mark');
    expect(marks.length).toBe(2);
    await fireEvent.focus(marks[0]);
    expect(view.container.querySelector('.chart-value')?.textContent).toContain('2');
    await u.click(screen.getByText('Data table'));
    const table = screen.getByRole('table');
    expect(within(table).getAllByRole('row')).toHaveLength(3);
    expect(within(table).getByText('4')).toBeTruthy();
    expect(view.container.querySelector('iframe,script')).toBeNull();
  },
);
test('malformed and executable-shaped persisted payloads fail locally; labels remain text', () => {
  for (const payload of [
    {},
    { ...chart, data: [{ x: 'A', values: [Infinity] }] },
    { ...chart, css: 'evil' },
    { ...chart, data: [{ x: 'A', values: [{ html: 'bad' }] }] },
  ])
    expect('invalid' in parseSurface(surface('chart', payload))).toBe(true);
  const view = render(MessageSurface, { surface: surface('chart', {}), onAnswer: vi.fn() });
  expect(screen.getByText('This chart could not be displayed.')).toBeTruthy();
  view.unmount();
  const rendered = render(MessageSurface, {
    surface: surface('chart', { ...chart, title: '<script>alert(1)</script>' }),
    onAnswer: vi.fn(),
  });
  expect(rendered.container.querySelector('script')).toBeNull();
  expect(screen.getByRole('heading').textContent).toBe('<script>alert(1)</script>');
});
test('graph layouts handle cycles deterministically; hierarchy validation rejects cycles', () => {
  const spec: DiagramSpec = {
    type: 'flow',
    title: 'Process',
    nodes: [
      { id: 'a', label: 'Read' },
      { id: 'b', label: 'Write' },
    ],
    edges: [
      { from: 'a', to: 'b' },
      { from: 'b', to: 'a' },
    ],
  };
  expect('invalid' in parseSurface(surface('diagram', spec))).toBe(false);
  expect('invalid' in parseSurface(surface('diagram', { ...spec, type: 'hierarchy' }))).toBe(true);
  const layout = diagramLayout(spec.nodes, spec.edges);
  expect(layout).toEqual(diagramLayout(spec.nodes, spec.edges));
  expect(JSON.stringify(layout)).not.toMatch(/NaN|Infinity/);
  expect(
    JSON.stringify(
      chartLayout({
        ...chart,
        data: [
          { x: 1, values: [-Number.MAX_VALUE] },
          { x: 2, values: [Number.MAX_VALUE] },
        ],
      }),
    ),
  ).not.toContain('NaN');
});
test('Study hints reveal sequentially without a request, empty/oversized answers cannot submit, and submission is guarded', async () => {
  let finish!: (accepted: boolean) => void;
  const onAnswer = vi.fn(() => new Promise<boolean>((resolve) => (finish = resolve)));
  render(LearningActivitySurface, { spec: activity, id: 'activity', onAnswer });
  const u = userEvent.setup();
  expect(screen.getByRole('button', { name: 'Submit answer' })).toHaveProperty('disabled', true);
  await u.click(screen.getByRole('button', { name: 'Hint' }));
  expect(screen.getByText('Follow the move.')).toBeTruthy();
  expect(screen.queryByText('Inspect the binding.')).toBeNull();
  await u.click(screen.getByRole('button', { name: 'Hint' }));
  expect(screen.getByText('Inspect the binding.')).toBeTruthy();
  expect(onAnswer).not.toHaveBeenCalled();
  await u.type(screen.getByRole('textbox', { name: 'Your answer' }), 'process');
  await u.click(screen.getByRole('button', { name: 'Submit answer' }));
  expect(screen.getByRole('button', { name: 'Sending…' })).toHaveProperty('disabled', true);
  expect(onAnswer).toHaveBeenCalledOnce();
  expect(onAnswer).toHaveBeenCalledWith('activity', 'Answer to “Ownership”:\n\nprocess');
  finish(true);
  await screen.findByRole('button', { name: 'Answer sent' });
  expect(activityAnswer(activity, 'é'.repeat(9000))).toBeNull();
});
test('multiple-choice responses resolve stable choice identifiers and never include a hidden answer', async () => {
  const spec: LearningActivity = {
    ...activity,
    answerType: 'multiple_choice',
    choices: [
      { id: 'A', label: 'main' },
      { id: 'B', label: 'process' },
    ],
  };
  expect(activityAnswer(spec, 'unknown')).toBeNull();
  const answer = vi.fn(async () => true);
  render(LearningActivitySurface, { spec, id: 'choice', onAnswer: answer });
  const u = userEvent.setup();
  await u.click(screen.getByRole('radio', { name: 'process' }));
  await u.click(screen.getByRole('button', { name: 'Submit answer' }));
  expect(answer).toHaveBeenCalledWith('choice', 'Answer to “Ownership”:\n\nB — process');
});

test('file selection remains available while a response generates and request capabilities remain guarded', async () => {
  const callbacks = props();
  render(Composer, { ...callbacks, phase: 'generating' });
  const u = userEvent.setup();
  const picker = screen.getByLabelText('Choose attachments') as HTMLInputElement;
  const click = vi.spyOn(picker, 'click');
  await open(u);
  expect(
    screen.getByRole('menuitemcheckbox', { name: /^Study/ }).getAttribute('aria-disabled'),
  ).toBe('true');
  await u.click(screen.getByRole('menuitem', { name: /^Add files/ }));
  expect(click).toHaveBeenCalledOnce();
});

test('an activity retained after provider interruption remains answerable once generation stops', async () => {
  const { default: ChatMessage } = await import('../src/components/ChatMessage.svelte');
  const { webMessage } = await import('./web-fixtures');
  const onActivityAnswer = vi.fn(async () => true);
  render(ChatMessage, {
    message: {
      ...webMessage,
      status: 'partial',
      content: 'Interrupted response',
      surfaces: [surface('learning_activity', activity)],
    },
    onActivityAnswer,
  });
  const u = userEvent.setup();
  await u.type(screen.getByRole('textbox', { name: 'Your answer' }), 'process');
  await u.click(screen.getByRole('button', { name: 'Submit answer' }));
  expect(onActivityAnswer).toHaveBeenCalledWith('surface', 'Answer to “Ownership”:\n\nprocess');
});
