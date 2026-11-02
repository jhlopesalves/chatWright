import { readFileSync } from 'node:fs';
import { explainerTiming } from '../src/lib/explainer-motion';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { tick } from 'svelte';
import ExplainerSurface from '../src/components/ExplainerSurface.svelte';
import MessageSurface from '../src/components/MessageSurface.svelte';
import DiagramSurface from '../src/components/DiagramSurface.svelte';
import { parseSurface, type MessageSurface as Surface } from '../src/lib/surfaces';
import { validateExplainer, sequenceState, explainerDescription } from '../src/lib/explainers';
import { diagramLayout } from '../src/lib/diagram-layout';
import { stateBoardLayout } from '../src/lib/state-board-layout';
import { rustArray, ownershipMove, textComparison, explainerFixtures } from './explainer-fixtures';

// Use the production timing vocabulary without requiring CSS interpolation in jsdom.
beforeEach(() => {
  const tokens = readFileSync('src/styles/tokens.css', 'utf8');
  for (const [name, value] of [...tokens.matchAll(/(--motion-[a-z]+): ([^;]+);/g)].map((m) => [
    m[1],
    m[2],
  ]))
    document.documentElement.style.setProperty(name, value);
});
const timing = () => explainerTiming(document.documentElement);
const playback = () => timing().settle + timing().rest;
afterEach(() => {
  cleanup();
  document.documentElement.removeAttribute('style');
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
const clone = <T>(v: T): T => structuredClone(v);
const cells = () => [...document.querySelectorAll<HTMLElement>('.sequence-cell')];
const active = () =>
  document.querySelector('.sequence-cell[data-role="active"]')?.getAttribute('data-item-id');

test('canonical fixtures validate, persist as an explainer kind, and reject unsafe presentation at every boundary', () => {
  for (const fixture of explainerFixtures) expect('invalid' in parseSurface(fixture)).toBe(false);
  for (const field of [
    'x',
    'y',
    'width',
    'height',
    'fontSize',
    'colour',
    'background',
    'CSS',
    'HTML',
    'svg',
    'onclick',
    'component',
    'url',
  ]) {
    for (const sample of [rustArray, ownershipMove, textComparison]) {
      const v = { ...sample, [field]: '<svg onload="alert(1)">' };
      expect(validateExplainer(v), field).toBe(false);
    }
    expect(
      validateExplainer({ ...rustArray, items: [{ ...rustArray.items[0], [field]: 'untrusted' }] }),
      field,
    ).toBe(false);
  }
  for (const type of ['canvas', 'html', 'svg', 'python'])
    expect(validateExplainer({ ...rustArray, type })).toBe(false);
});

test('sequence references, all collection limits, strings, roles, duplicates and range direction are checked before layout', () => {
  const variants = [
    { ...rustArray, items: [rustArray.items[0], rustArray.items[0]] },
    { ...rustArray, items: Array(61).fill(rustArray.items[0]) },
    { ...rustArray, steps: Array(41).fill(rustArray.steps[0]) },
    { ...rustArray, items: [{ ...rustArray.items[0], label: 'x'.repeat(201) }] },
    { ...rustArray, items: [{ ...rustArray.items[0], detail: 'x'.repeat(501) }] },
    { ...rustArray, items: [{ ...rustArray.items[0], indexLabel: 'x'.repeat(81) }] },
    { ...rustArray, items: [{ ...rustArray.items[0], role: 'red' }] },
    { ...rustArray, steps: [{ ...rustArray.steps[0], explanation: 'x'.repeat(1001) }] },
    ...[
      'pointer',
      'range-start',
      'range-end',
      'override',
      'reversed',
      'pointers',
      'ranges',
      'overrides',
      'pointer-role',
      'range-role',
    ].map((kind) => {
      const v = clone(rustArray),
        step = v.steps[1];
      if (kind === 'pointer') step.pointers[0].targetId = 'missing';
      if (kind === 'range-start') v.steps[2].ranges[0].startId = 'missing';
      if (kind === 'range-end') v.steps[2].ranges[0].endId = 'missing';
      if (kind === 'override') step.itemOverrides[0].id = 'missing';
      if (kind === 'reversed') v.steps[2].ranges[0].startId = 'a4';
      if (kind === 'pointers') step.pointers = Array(7).fill(step.pointers[0]);
      if (kind === 'ranges') v.steps[2].ranges = Array(7).fill(v.steps[2].ranges[0]);
      if (kind === 'overrides') step.itemOverrides = [step.itemOverrides[0], step.itemOverrides[0]];
      if (kind === 'pointer-role') Object.assign(step.pointers[0], { role: 'bad' });
      if (kind === 'range-role') Object.assign(v.steps[2].ranges[0], { role: 'bad' });
      return v;
    }),
  ];
  for (const v of variants) expect(validateExplainer(v), JSON.stringify(v)).toBe(false);
  const multiple = clone(rustArray);
  multiple.steps[1].pointers.push({ label: 'end', targetId: 'a4', role: 'target' });
  multiple.steps[2].ranges.push({ startId: 'a0', endId: 'a4', label: 'all', role: 'selected' });
  expect(validateExplainer(multiple)).toBe(true);
  expect(
    sequenceState(rustArray, 2)
      .filter((i) => i.ranges.length)
      .map((i) => i.label),
  ).toEqual(['20', '30', '40']);
});

test('comparison and board validation preserves bounded structures and global identifier/reference integrity', () => {
  const four = clone(textComparison);
  four.panels.push(
    ...four.panels.map((p, i) => ({
      ...p,
      id: `panel${i}`,
      items: p.items.map((item, n) => ({ ...item, id: `item${i}-${n}` })),
    })),
  );
  expect(validateExplainer(four)).toBe(true);
  for (const panels of [textComparison.panels.slice(0, 1), [...four.panels, four.panels[0]]])
    expect(validateExplainer({ ...textComparison, panels })).toBe(false);
  const comparison = clone(textComparison);
  comparison.panels[1].items[0].id = comparison.panels[0].id;
  expect(validateExplainer(comparison)).toBe(false);
  const board = clone(ownershipMove);
  board.steps[0].connections[0].toId = 'missing';
  expect(validateExplainer(board)).toBe(false);
  for (const variant of [
    { ...ownershipMove, lanes: Array(7).fill(ownershipMove.lanes[0]) },
    { ...ownershipMove, steps: Array(31).fill(ownershipMove.steps[0]) },
    {
      ...ownershipMove,
      lanes: [
        { ...ownershipMove.lanes[0], items: Array(51).fill(ownershipMove.lanes[0].items[0]) },
      ],
    },
    { ...ownershipMove, lanes: [ownershipMove.lanes[0], ownershipMove.lanes[0]] },
    {
      ...textComparison,
      panels: [
        { ...textComparison.panels[0], items: Array(21).fill(textComparison.panels[0].items[0]) },
        textComparison.panels[1],
      ],
    },
  ])
    expect(validateExplainer(variant)).toBe(false);
  expect(validateExplainer(ownershipMove)).toBe(true);
  const one = stateBoardLayout(ownershipMove, 0),
    two = stateBoardLayout(ownershipMove, 1);
  expect(one.positioned.map(({ x, y, width, height }) => ({ x, y, width, height }))).toEqual(
    two.positioned.map(({ x, y, width, height }) => ({ x, y, width, height })),
  );
  expect(one.connections[0].edge.fromId).toBe('main-s');
  expect(two.connections[0].edge.fromId).toBe('consume-value');
  expect(JSON.stringify(two)).not.toMatch(/NaN|Infinity/);
});

test('the Rust array is spatial and interactive: indexing, one contiguous slice and five iteration positions', async () => {
  const { container } = render(ExplainerSurface, { spec: rustArray });
  const u = userEvent.setup();
  expect(cells()).toHaveLength(5);
  expect([...container.querySelectorAll('.sequence-index')].map((i) => i.textContent)).toEqual([
    '0',
    '1',
    '2',
    '3',
    '4',
  ]);
  expect(screen.getByRole('button', { name: 'Previous' })).toHaveProperty('disabled', true);
  expect(active()).toBeUndefined();
  await u.click(screen.getByRole('button', { name: 'Next' }));
  expect(active()).toBe('a2');
  expect(screen.getByText('Step 2 of 8')).toBeTruthy();
  expect(container.querySelector('.sequence-pointer')?.getAttribute('data-target')).toBe('a2');
  await u.click(screen.getByRole('button', { name: 'Index 2: 30, active' }));
  expect(container.querySelector('.sequence-inspection')?.textContent).toContain(
    'arr[2] evaluates to 30.',
  );
  await u.click(screen.getByRole('button', { name: 'Next' }));
  expect(container.querySelectorAll('.sequence-slot.in-range')).toHaveLength(3);
  const range = container.querySelector<HTMLElement>('.sequence-range')!;
  expect(range.style.gridColumn).toBe('2 / 5');
  expect(range.textContent).toContain('&arr[1..4]');
  for (let index = 0; index < 5; index++) {
    await u.click(screen.getByRole('button', { name: 'Next' }));
    expect(active()).toBe(`a${index}`);
    expect(container.querySelector('.sequence-pointer')?.getAttribute('data-target')).toBe(
      `a${index}`,
    );
  }
  expect(screen.getByRole('button', { name: 'Next' })).toHaveProperty('disabled', true);
  await u.click(screen.getByRole('button', { name: 'Previous' }));
  expect(active()).toBe('a3');
  await u.click(screen.getByRole('button', { name: 'Reset' }));
  expect(active()).toBeUndefined();
  expect(screen.getByText('Step 1 of 8')).toBeTruthy();
});

test('Play advances discretely, stops on manual input/final state, and clears timers on destroy', async () => {
  vi.useFakeTimers();
  const { unmount } = render(ExplainerSurface, { spec: rustArray });
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  await vi.advanceTimersByTimeAsync(playback());
  await tick();
  expect(active()).toBe('a2');
  await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  await vi.advanceTimersByTimeAsync(timing().settle + 20);
  expect(vi.getTimerCount()).toBe(0);
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  await vi.advanceTimersByTimeAsync(playback() * 8);
  await tick();
  expect(screen.getByText('Step 8 of 8')).toBeTruthy();
  await vi.advanceTimersByTimeAsync(20);
  expect(vi.getTimerCount()).toBe(0);
  await fireEvent.click(screen.getByRole('button', { name: 'Reset' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
  await vi.advanceTimersByTimeAsync(timing().settle + 20);
  expect(vi.getTimerCount()).toBe(0);
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  unmount();
  await vi.advanceTimersByTimeAsync(20);
  expect(vi.getTimerCount()).toBe(0);
});

test('offscreen and hidden-document playback stops, including conversation navigation/unmount', async () => {
  let intersect: IntersectionObserverCallback | undefined;
  const disconnect = vi.fn();
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(callback: IntersectionObserverCallback) {
        intersect = callback;
      }
      observe() {}
      disconnect = disconnect;
    },
  );
  vi.useFakeTimers();
  const { unmount } = render(ExplainerSurface, { spec: rustArray });
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  intersect!([{ isIntersecting: false } as IntersectionObserverEntry], {} as IntersectionObserver);
  await tick();
  await vi.advanceTimersByTimeAsync(20);
  expect(vi.getTimerCount()).toBe(0);
  expect(screen.getByRole('button', { name: 'Play' })).toBeTruthy();
  intersect!([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver);
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  Object.defineProperty(document, 'hidden', { configurable: true, value: true });
  document.dispatchEvent(new Event('visibilitychange'));
  await tick();
  await vi.advanceTimersByTimeAsync(20);
  expect(vi.getTimerCount()).toBe(0);
  Object.defineProperty(document, 'hidden', { configurable: true, value: false });
  unmount();
  expect(disconnect).toHaveBeenCalled();
});

test('keyboard controls and cell inspection are meaningful; text alternatives follow the active state', async () => {
  render(ExplainerSurface, { spec: rustArray });
  const u = userEvent.setup();
  const next = screen.getByRole('button', { name: 'Next' });
  next.focus();
  await u.keyboard('{Enter}');
  expect(active()).toBe('a2');
  const cell = screen.getByRole('button', { name: 'Index 2: 30, active' });
  cell.focus();
  await tick();
  expect(document.querySelector('.sequence-inspection')?.textContent).toContain('Index 2');
  await u.click(screen.getByText('Text description'));
  expect(document.querySelector('.explainer-description')?.textContent).toContain(
    'Pointer arr[2] → 30 → 30',
  );
  expect(explainerDescription(rustArray, 2).join(' ')).toContain('index 1 through 3, inclusive');
  expect(explainerDescription(ownershipMove, 1).join(' ')).toContain('consume.value → "hello"');
});

test('state board and comparison render native semantics and escaped text; malformed persisted data stays isolated', async () => {
  const { container, unmount } = render(ExplainerSurface, { spec: ownershipMove });
  expect(container.querySelector('.state-connection')?.getAttribute('data-from')).toBe('main-s');
  await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(container.querySelector('.state-connection')?.getAttribute('data-from')).toBe(
    'consume-value',
  );
  expect(container.querySelector('[data-item-id="main-s"]')?.getAttribute('data-role')).toBe(
    'muted',
  );
  unmount();
  const comparison = clone(textComparison);
  comparison.panels[0].items[0].label = '<img src="https://invalid" onerror="alert(1)">';
  const c = render(ExplainerSurface, { spec: comparison });
  expect(c.container.querySelectorAll('.comparison-panel')).toHaveLength(2);
  expect(c.container.querySelector('img')).toBeNull();
  expect(c.container.textContent).toContain('<img src=');
  c.unmount();
  render(MessageSurface, {
    surface: { ...explainerFixtures[0], payload: {} } as Surface,
    onAnswer: vi.fn(),
  });
  expect(screen.getByText('This visual explanation could not be displayed.')).toBeTruthy();
});

test('old neutral diagrams and bounded semantic node/edge/timeline roles remain renderable', () => {
  const spec = {
    type: 'flow' as const,
    title: 'Flow',
    nodes: [
      { id: 'a', label: 'A' },
      { id: 'b', label: 'B', role: 'active' as const },
    ],
    edges: [{ from: 'a', to: 'b', role: 'target' as const }],
  };
  const surface = {
    id: 'd',
    messageId: 'm',
    sequence: 0,
    createdAt: 't',
    kind: 'diagram' as const,
    payload: spec,
  };
  expect('invalid' in parseSurface(surface)).toBe(false);
  const { container } = render(DiagramSurface, { spec, id: 'd' });
  expect(container.querySelector('g[data-role="neutral"]')).toBeTruthy();
  expect(container.querySelector('.diagram-edge[data-role="target"]')).toBeTruthy();
  expect(
    'invalid' in
      parseSurface({
        ...surface,
        payload: { ...spec, nodes: [{ ...spec.nodes[0], role: 'css-class' }] },
      } as Surface),
  ).toBe(true);
});

test('a replacement spec resets ephemeral interaction state before deriving its active step', async () => {
  const { rerender } = render(ExplainerSurface, { spec: rustArray });
  for (let i = 0; i < 7; i++) await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  await rerender({ spec: ownershipMove });
  expect(screen.getByText('Step 1 of 2')).toBeTruthy();
  expect(document.querySelector('.state-connection')?.getAttribute('data-from')).toBe('main-s');
});

test('hierarchy layout gives siblings and connecting branches more space while remaining deterministic', () => {
  const nodes = [
    { id: 'root', label: 'Root' },
    { id: 'a', label: 'A' },
    { id: 'b', label: 'B' },
  ];
  const edges = [
    { from: 'root', to: 'a' },
    { from: 'root', to: 'b' },
  ];
  const flow = diagramLayout(nodes, edges),
    hierarchy = diagramLayout(nodes, edges, 'hierarchy');
  expect(hierarchy.width).toBeGreaterThan(flow.width);
  expect(hierarchy.positioned[1].y).toBeGreaterThan(flow.positioned[1].y);
  expect(hierarchy).toEqual(diagramLayout(nodes, edges, 'hierarchy'));
});

test('persistent board items and unchanged semantic edges retain identity while outgoing representations remain bounded', async () => {
  vi.useFakeTimers();
  const board = clone(ownershipMove);
  board.steps.push({
    ...board.steps[1],
    title: 'Inspect the same owner',
    explanation: 'The allocation remains unchanged.',
  });
  const { container, unmount } = render(ExplainerSurface, { spec: board });
  const original = container.querySelector('[data-item-id="main-s"]');
  const hidden = container.querySelector('[data-item-id="consume-value"]');
  expect(hidden?.getAttribute('aria-hidden')).toBe('true');
  expect(hidden?.hasAttribute('tabindex')).toBe(false);
  await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(container.querySelector('[data-item-id="main-s"]')).toBe(original);
  expect(hidden?.getAttribute('aria-hidden')).toBe('false');
  expect(hidden?.getAttribute('tabindex')).toBe('0');
  expect(container.querySelectorAll('.state-edge-copy.motion-exit')).toHaveLength(1);
  expect(container.querySelectorAll('.state-item-detail.motion-exit').length).toBeGreaterThan(0);
  const edge = container.querySelector(
    '.state-edge-copy:not([aria-hidden="true"]) .state-connection',
  );
  await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(container.querySelector('.state-connection')).toBe(edge);
  for (let i = 0; i < 6; i++) {
    await fireEvent.click(
      screen.getByRole('button', {
        name: `Go to step ${i % 2 ? 2 : 1}: ${board.steps[i % 2 ? 1 : 0].title}`,
      }),
    );
    expect(container.querySelectorAll('.state-edge-copy').length).toBeLessThanOrEqual(2);
    expect(container.querySelectorAll('.explainer-step-copy').length).toBeLessThanOrEqual(2);
  }
  await vi.advanceTimersByTimeAsync(timing().settle + 20);
  expect(container.querySelector('.motion-exit')).toBeNull();
  unmount();
  expect(vi.getTimerCount()).toBe(0);
});

test('board inspection exposes full details and identical neighbour emphasis through pointer, focus and activation', async () => {
  const { container } = render(ExplainerSurface, { spec: ownershipMove });
  const item = container.querySelector<SVGGElement>('[data-item-id="main-s"]')!;
  const heap = container.querySelector('[data-item-id="hello"]')!;
  await fireEvent.mouseEnter(item);
  expect(item.classList.contains('is-connected')).toBe(true);
  expect(heap.classList.contains('is-connected')).toBe(true);
  expect(container.querySelectorAll('.state-edge.is-connected')).toHaveLength(1);
  await fireEvent.mouseLeave(item);
  expect(container.querySelector('.is-connected')).toBeNull();
  await fireEvent.focus(item);
  expect(
    container.querySelector('.state-board-inspection .inspection-copy')?.textContent,
  ).toContain('Owns the String');
  expect(container.querySelectorAll('.state-edge.is-connected')).toHaveLength(1);
  await fireEvent.keyDown(item, { key: 'Escape' });
  expect(container.querySelector('.is-connected')).toBeNull();
  await fireEvent.keyDown(item, { key: 'Enter' });
  expect(container.querySelectorAll('.state-edge.is-connected')).toHaveLength(1);
  await fireEvent.blur(item);
  expect(container.querySelector('.is-connected')).toBeNull();
});

test('reduced-motion changes settle retained layers immediately, preserve playback and remove their listener on destroy', async () => {
  vi.useFakeTimers();
  const media = new EventTarget() as EventTarget & { matches: boolean };
  media.matches = false;
  const remove = vi.spyOn(media, 'removeEventListener');
  vi.stubGlobal('matchMedia', () => media);
  const { container, unmount } = render(ExplainerSurface, { spec: ownershipMove });
  await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(container.querySelector('.motion-exit')).not.toBeNull();
  media.matches = true;
  media.dispatchEvent(new Event('change'));
  await tick();
  expect(container.querySelector('.motion-exit')).toBeNull();
  expect(container.querySelector('.explainer')?.getAttribute('data-motion')).toBe('off');
  expect(vi.getTimerCount()).toBe(0);
  await fireEvent.click(screen.getByRole('button', { name: 'Reset' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  await vi.advanceTimersByTimeAsync(playback());
  expect(container.querySelector('.state-connection')?.getAttribute('data-from')).toBe(
    'consume-value',
  );
  expect(container.querySelector('.motion-exit')).toBeNull();
  unmount();
  expect(vi.getTimerCount()).toBe(0);
  expect(remove).toHaveBeenCalledWith('change', expect.any(Function));
});

test('edge identity and routing survive reordering and discriminate valid duplicate connections', () => {
  const spec = clone(ownershipMove);
  spec.steps[0].itemOverrides = [];
  spec.steps[0].connections.push({ fromId: 'hello', toId: 'main-s', label: 'reverse' });
  const original = stateBoardLayout(spec, 0).connections;
  spec.steps[0].connections.reverse();
  const reordered = stateBoardLayout(spec, 0).connections;
  expect(reordered.map((c) => c.key).sort()).toEqual(original.map((c) => c.key).sort());
  spec.steps[0].connections.push(spec.steps[0].connections[0]);
  const duplicates = stateBoardLayout(spec, 0).connections;
  expect(new Set(duplicates.map((c) => c.key)).size).toBe(3);
});

test('long explainers use one labelled progress slider and direct jumps stop playback', async () => {
  const spec = clone(rustArray);
  spec.steps = Array.from({ length: 40 }, (_, i) => ({
    ...spec.steps[i % 8],
    title: `State ${i + 1}`,
  }));
  const { container, unmount } = render(ExplainerSurface, { spec });
  expect(container.querySelector('.explainer-progress button')).toBeNull();
  const slider = screen.getByRole('slider', { name: 'Explanation step' });
  await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
  await fireEvent.input(slider, { target: { value: '35' } });
  expect(slider.getAttribute('aria-valuetext')).toBe('Step 35: State 35');
  expect(screen.getByRole('button', { name: 'Play' }).getAttribute('aria-pressed')).toBe('false');
  unmount();
});

test('leaving view and hiding the document clear transitions as well as playback, without auto-resume', async () => {
  let intersect: IntersectionObserverCallback;
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(callback: IntersectionObserverCallback) {
        intersect = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  vi.useFakeTimers();
  const { container, unmount } = render(ExplainerSurface, { spec: ownershipMove });
  await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
  expect(container.querySelector('.motion-exit')).not.toBeNull();
  intersect!([{ isIntersecting: false } as IntersectionObserverEntry], {} as IntersectionObserver);
  await tick();
  expect(container.querySelector('.motion-exit')).toBeNull();
  expect(vi.getTimerCount()).toBe(0);
  intersect!([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver);
  await tick();
  await fireEvent.click(screen.getByRole('button', { name: 'Reset' }));
  expect(container.querySelector('.motion-exit')).not.toBeNull();
  Object.defineProperty(document, 'hidden', { configurable: true, value: true });
  document.dispatchEvent(new Event('visibilitychange'));
  await tick();
  expect(container.querySelector('.motion-exit')).toBeNull();
  expect(vi.getTimerCount()).toBe(0);
  Object.defineProperty(document, 'hidden', { configurable: true, value: false });
  document.dispatchEvent(new Event('visibilitychange'));
  await tick();
  expect(screen.getByRole('button', { name: 'Play' }).getAttribute('aria-pressed')).toBe('false');
  unmount();
});

test('the initial active cell is revealed locally when the first snapshot starts beyond the viewport', async () => {
  const spec = clone(rustArray);
  spec.steps[0].itemOverrides = [{ id: 'a4', role: 'active' }];
  const scrollTo = vi.fn();
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollTo');
  Object.defineProperty(HTMLElement.prototype, 'scrollTo', { configurable: true, value: scrollTo });
  const rect = vi
    .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
    .mockImplementation(function (this: HTMLElement) {
      return {
        left: this.classList.contains('sequence-cell') ? 200 : 0,
        right: this.classList.contains('sequence-cell') ? 300 : 100,
      } as DOMRect;
    });
  try {
    render(ExplainerSurface, { spec });
    await tick();
    await waitFor(() => expect(scrollTo).toHaveBeenCalled());
    expect(scrollTo.mock.calls[0][0].left).toBeGreaterThan(0);
  } finally {
    rect.mockRestore();
    if (original) Object.defineProperty(HTMLElement.prototype, 'scrollTo', original);
    else Reflect.deleteProperty(HTMLElement.prototype, 'scrollTo');
  }
});
