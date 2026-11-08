import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { get } from 'svelte/store';
import ModelExplorer from '../src/components/ModelExplorer.svelte';
import ModelPicker from '../src/components/ModelPicker.svelte';
import ModelDetails from '../src/components/ModelDetails.svelte';
import {
  catalogueDate,
  catalogueStale,
  exploreModels,
  freeTokenPricing,
  modelPrices,
  priceNumber,
  reasoningCapability,
  tokenPrice,
  toolCapability,
} from '../src/lib/model-catalogue';
import { createModelPreferences, modelKey } from '../src/lib/model-preferences';
import { explorerModel, explorerModels } from './model-explorer-fixtures';

beforeEach(() => localStorage.clear());
afterEach(cleanup);
const props = () => ({
  models: explorerModels,
  onClose: vi.fn(),
  onUse: vi.fn(),
  onNewChat: vi.fn(),
  onSettings: vi.fn(),
  onRefresh: vi.fn(async () => {}),
  currentAvailable: true,
});

test('search covers identity, author and description; Explorer excludes non-text and unverified Direct entries', () => {
  expect(exploreModels(explorerModels)).toHaveLength(4);
  expect(exploreModels(explorerModels, { query: 'EXAMPLE multilingual atlas' })).toEqual([
    explorerModel,
  ]);
  expect(exploreModels(explorerModels, { provider: 'openai' }).map((m) => m.id)).toEqual([
    'documented-direct',
  ]);
  expect(exploreModels(explorerModels, { tools: true, reasoning: true, input: 'image' })).toEqual([
    explorerModel,
  ]);
  expect(toolCapability(explorerModels[2])).toBeNull();
  expect(reasoningCapability(explorerModels[2])).toBeNull();
});

test('prices use provider units, reject coercion and retain very small nonzero amounts', () => {
  for (const value of [
    null,
    undefined,
    '',
    ' ',
    false,
    {},
    '-1',
    'NaN',
    'Infinity',
    '0x0',
    '1e-999',
  ])
    expect(priceNumber(value)).toBeNull();
  expect(tokenPrice(explorerModel, 'input')).toBe(1);
  expect(
    tokenPrice({ ...explorerModel, metadata: { pricing: { prompt: '1e307' } } }, 'input'),
  ).toBeNull();
  expect(tokenPrice(explorerModels[3], 'input')).toBe(2);
  expect(tokenPrice({ ...explorerModels[3], metadata: {} }, 'input')).toBeNull();
  expect(
    modelPrices({ ...explorerModel, metadata: { pricing: { prompt: '0.00000000000001' } } })[0],
  ).not.toMatch(/\$0\.00/);
  expect(freeTokenPricing(explorerModels[1])).toBe(true);
  expect(freeTokenPricing(explorerModels[2])).toBe(false);
  expect(
    freeTokenPricing({
      ...explorerModels[1],
      metadata: { pricing: { prompt: '0', completion: '0', overrides: [{ prompt: '0.1' }] } },
    }),
  ).toBe(false);
  expect(
    freeTokenPricing({
      ...explorerModels[1],
      metadata: { pricing: { prompt: '0', completion: '0', request: '0.01' } },
    }),
  ).toBe(false);
});

test('sorting puts unknowns last, respects date/context/rate direction and never mutates source', () => {
  const original = [...explorerModels];
  for (const sort of ['context', 'input', 'output', 'newest'] as const) {
    const result = exploreModels(explorerModels, { sort });
    expect(result.at(-1)?.id).toBe('example/unknown:free');
  }
  expect(exploreModels(explorerModels, { sort: 'input' })[0].id).toBe('example/free');
  expect(exploreModels(explorerModels, { sort: 'context' })[0].contextLength).toBe(128000);
  expect(exploreModels(explorerModels, { sort: 'newest' })[0]).toBe(explorerModel);
  expect(explorerModels).toEqual(original);
  expect(catalogueDate('nonsense')).toBe('Unknown');
  expect(catalogueDate('2025-06')).toBe('Jun 2025');
  expect(
    freeTokenPricing({
      ...explorerModels[1],
      metadata: { pricing: { prompt: '0', completion: '0' }, pricingRulesUnknown: true },
    }),
  ).toBe(false);
  expect(catalogueStale([{ ...explorerModel, fetchedAt: 'invalid' }])).toBe(true);
});

test('preferences preserve recent key, qualify provider identities, persist, synchronise and tolerate damaged storage', () => {
  localStorage.setItem(
    'personal-chat-recent-models',
    JSON.stringify(['openai:same', 'openrouter:same', 'invalid', null]),
  );
  localStorage.setItem('personal-chat-favourite-models-v1', 'broken json');
  const preferences = createModelPreferences();
  const snapshots: unknown[] = [];
  const unsubscribe = preferences.subscribe((value) => snapshots.push(value));
  expect(get(preferences).recent).toEqual(['openai:same', 'openrouter:same']);
  preferences.toggleFavourite(explorerModel);
  preferences.remember(explorerModel);
  expect(get(preferences).favourites).toEqual([modelKey(explorerModel)]);
  expect(JSON.parse(localStorage.getItem('personal-chat-recent-models')!)[0]).toBe(
    modelKey(explorerModel),
  );
  const reloaded = createModelPreferences();
  expect(get(reloaded).favourites).toEqual([modelKey(explorerModel)]);
  localStorage.setItem('personal-chat-favourite-models-v1', '[]');
  window.dispatchEvent(new StorageEvent('storage', { key: 'personal-chat-favourite-models-v1' }));
  expect(get(preferences).favourites).toEqual([]);
  expect(snapshots.length).toBeGreaterThan(2);
  unsubscribe();
});

test('filtering and favouriting never select; shared favourites appear immediately in the picker', async () => {
  const user = userEvent.setup();
  const onSelect = vi.fn();
  render(ModelPicker, {
    models: explorerModels,
    providerId: 'openrouter',
    modelId: explorerModel.id,
    onSelect,
  });
  const callbacks = props();
  const explorer = render(ModelExplorer, callbacks);
  const dialog = within(screen.getByRole('dialog', { name: 'Model Explorer' }));
  await user.type(dialog.getByRole('searchbox'), 'multilingual');
  expect(dialog.getAllByRole('button', { name: /^Inspect / })).toHaveLength(1);
  await user.click(dialog.getByRole('button', { name: 'Favourite Example: Atlas', exact: true }));
  expect(callbacks.onUse).not.toHaveBeenCalled();
  expect(callbacks.onNewChat).not.toHaveBeenCalled();
  expect(onSelect).not.toHaveBeenCalled();
  explorer.unmount();
  await user.click(screen.getByRole('button', { name: /^Choose model:/ }));
  const picker = within(screen.getByRole('dialog', { name: 'Choose a model' }));
  expect(picker.getByRole('heading', { name: 'Favourites' })).toBeTruthy();
  expect(
    picker.getByRole('button', { name: 'Remove favourite' }).getAttribute('aria-pressed'),
  ).toBe('true');
  await user.click(picker.getByRole('button', { name: 'Remove favourite' }));
  expect(picker.queryByRole('heading', { name: 'Favourites' })).toBeNull();
  expect(onSelect).not.toHaveBeenCalled();
});

test('details retain provider descriptions, dates, complete rules and unknown values without HTML execution', () => {
  const { container } = render(ModelDetails, {
    model: {
      ...explorerModel,
      metadata: { ...explorerModel.metadata, description: '<script>bad()</script>' },
    },
    expanded: true,
  });
  expect(screen.getByText('<script>bad()</script>')).toBeTruthy();
  expect(container.querySelector('script')).toBeNull();
  expect(screen.getByText('1 Jun 2025')).toBeTruthy();
  expect(screen.getByText('1 Jun 2027')).toBeTruthy();
  expect(container.textContent).toContain('utc_start');
  expect(container.textContent).toContain('900');
  expect(container.textContent).toContain('provider-reported');
  expect(container.textContent).toContain('audio, video or image generation');
});

test('explicit actions use the inspected model and compatibility disables only current-chat use', async () => {
  const user = userEvent.setup();
  const callbacks = props();
  const { rerender } = render(ModelExplorer, {
    ...callbacks,
    requiredInput: [{ kind: 'image', originalName: 'chart.png' }],
  });
  await user.click(screen.getByRole('button', { name: 'Inspect Example: Free text' }));
  expect(screen.getByRole('button', { name: 'Use in this conversation' })).toHaveProperty(
    'disabled',
    true,
  );
  await user.click(screen.getByRole('button', { name: 'Start new chat' }));
  expect(callbacks.onNewChat).toHaveBeenCalledExactlyOnceWith(explorerModels[1]);
  await rerender({ ...callbacks, currentBusy: true });
  expect(screen.getByRole('button', { name: 'Use in this conversation' })).toHaveProperty(
    'disabled',
    true,
  );
  await rerender({ ...callbacks, currentBusy: false, requiredInput: [] });
  await user.click(screen.getByRole('button', { name: 'Use in this conversation' }));
  expect(callbacks.onUse).toHaveBeenCalledExactlyOnceWith(explorerModels[1]);
});

test('loading, refresh failure, missing providers and empty states remain operable', async () => {
  const user = userEvent.setup();
  const callbacks = props();
  const { rerender } = render(ModelExplorer, { ...callbacks, refreshingProviders: ['openrouter'] });
  expect(screen.getByRole('status').textContent).toContain('Cached models remain available');
  await rerender({
    ...callbacks,
    refreshingProviders: [],
    onRefresh: vi.fn(async () => {
      throw new Error('Offline fixture');
    }),
  });
  await user.click(screen.getByRole('button', { name: 'Refresh OpenRouter models' }));
  expect((await screen.findByRole('alert')).textContent).toContain('Offline fixture');
  await rerender({ ...callbacks, configuredProviders: [] });
  expect(screen.getByRole('button', { name: 'Start new chat' })).toHaveProperty('disabled', true);
  await rerender({ ...callbacks, models: [], configuredProviders: [] });
  expect(screen.getByText('No cached models yet')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Open provider settings' }));
  expect(callbacks.onSettings).toHaveBeenCalledOnce();
});

test('Explorer keyboard focus is trapped and Escape requests close', async () => {
  const user = userEvent.setup();
  const callbacks = props();
  render(ModelExplorer, callbacks);
  await screen.findByRole('searchbox');
  await user.tab({ shift: true });
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Close', exact: true }));
  await user.keyboard('{Escape}');
  expect(callbacks.onClose).toHaveBeenCalledOnce();
});

test('revision rather than optional facts controls metadata upgrades', () => {
  const now = Date.now();
  const current = {
    ...explorerModel,
    fetchedAt: new Date(now).toISOString(),
    metadata: { catalogueRevision: 1 },
  };
  expect(catalogueStale([current], now)).toBe(false);
  for (const catalogueRevision of [undefined, null, 0, NaN])
    expect(catalogueStale([{ ...current, metadata: { catalogueRevision } }], now)).toBe(true);
  expect(
    catalogueStale([{ ...current, fetchedAt: new Date(now - 86400001).toISOString() }], now),
  ).toBe(true);
});
