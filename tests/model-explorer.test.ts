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
  tokenLimit,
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
  expect(modelPrices({ ...explorerModel, metadata: {} })).toEqual([
    '$1.00/M input',
    '$4.00/M output',
  ]);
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
    configuredProviders: ['openai', 'openrouter'],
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
    refreshErrors: { openrouter: 'Offline fixture. Check provider settings and retry.' },
  });
  await user.click(screen.getByRole('button', { name: 'Refresh OpenRouter models' }));
  expect(callbacks.onRefresh).toHaveBeenCalledWith('openrouter');
  expect((await screen.findByRole('alert')).textContent).toContain('Offline fixture');
  await rerender({ ...callbacks, refreshErrors: {} });
  expect(screen.queryByRole('alert')).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Inspect Example: Atlas' }));
  await rerender({ ...callbacks, configuredProviders: [] });
  expect(screen.getByRole('button', { name: 'Start new chat' })).toHaveProperty('disabled', true);
  await rerender({ ...callbacks, models: [], configuredProviders: ['openrouter'] });
  await user.click(screen.getByRole('button', { name: 'Refresh catalogue', exact: true }));
  expect(callbacks.onRefresh).toHaveBeenCalledWith('openrouter');
  await rerender({ ...callbacks, models: [], configuredProviders: [] });
  expect(screen.getByText('No cached models yet')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Open provider settings' }));
  expect(callbacks.onSettings).toHaveBeenCalledOnce();
});

test('credential invalidation makes freshly dated catalogues stale and labels their provenance', () => {
  const model = {
    ...explorerModel,
    fetchedAt: new Date().toISOString(),
    metadata: { ...explorerModel.metadata, catalogueCredentialChanged: true },
  };
  expect(catalogueStale([model])).toBe(true);
  render(ModelDetails, { model, expanded: true });
  expect(screen.getByText(/Cached under a previous provider configuration/)).toBeTruthy();
});

test('additional rates have one currency and unit, and missing rates do not acquire a unit', () => {
  render(ModelDetails, {
    model: {
      ...explorerModel,
      metadata: {
        ...explorerModel.metadata,
        pricing: { ...explorerModel.metadata!.pricing, request: '0.001', image: null },
      },
    },
    expanded: true,
  });
  expect(screen.getByText('0.001 USD per request')).toBeTruthy();
  expect(screen.queryByText(/\$[\d.]+ USD/)).toBeNull();
  expect(screen.queryByText(/Not reported USD per/)).toBeNull();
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

test('initial inspection uses the conversation model, remains stable through filters and handles catalogue removal', async () => {
  const user = userEvent.setup();
  const callbacks = { ...props(), currentKey: modelKey(explorerModels[1]) };
  const { rerender } = render(ModelExplorer, callbacks);
  const profile = within(screen.getByRole('region', { name: 'Model inspection' }));
  expect(profile.getByRole('heading', { name: 'Example: Free text' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Current model' })).toHaveProperty('disabled', true);
  await user.type(screen.getByRole('searchbox'), 'Atlas');
  expect(profile.getByRole('heading', { name: 'Example: Free text' })).toBeTruthy();
  expect(screen.getByRole('status').textContent).toContain('outside the current results');
  await user.selectOptions(screen.getByRole('combobox', { name: 'Sort by' }), 'output');
  expect(callbacks.onUse).not.toHaveBeenCalled();
  await rerender({ ...callbacks, models: [explorerModel] });
  expect(profile.getByRole('heading', { name: 'Model no longer in the catalogue' })).toBeTruthy();
  expect(profile.queryByRole('button', { name: 'Start new chat' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Inspect Example: Atlas' }));
  expect(profile.getByRole('heading', { name: 'Example: Atlas' })).toBe(document.activeElement);
  expect(callbacks.onUse).not.toHaveBeenCalled();
});

test.each(['', 'openrouter:missing'])(
  'absent current model %s opens a neutral discovery state',
  (currentKey) => {
    render(ModelExplorer, { ...props(), currentKey });
    expect(screen.queryByRole('button', { name: 'Start new chat' })).toBeNull();
    expect(
      screen
        .getAllByRole('button', { name: /^Inspect / })
        .every((button) => button.getAttribute('aria-pressed') === 'false'),
    ).toBe(true);
  },
);

test('inspection returns focus to its card and keeps advanced fields collapsed', async () => {
  const user = userEvent.setup();
  render(ModelExplorer, props());
  const trigger = screen.getByRole('button', { name: 'Inspect Example: Atlas' });
  await user.click(trigger);
  const summary = screen.getByText('Technical details and sources');
  expect(summary.closest('details')?.open).toBe(false);
  expect(screen.getByRole('region', { name: 'Token pricing' }).textContent).toContain(
    'Conditional pricing applies',
  );
  await user.click(summary);
  expect(screen.getByText('1 Jun 2027')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Back to models' }));
  expect(document.activeElement).toBe(trigger);
});

test('token counts stay decimal and invalid limits stay unknown; conditional fees never pass the free filter', () => {
  expect(tokenLimit(131072)).toBe('131,072');
  expect(tokenLimit(128000)).toBe('128K');
  for (const value of [0, -1, NaN, Infinity, 1.5]) expect(tokenLimit(value)).toBe('Unknown');
  for (const charge of [
    { image: '0.1' },
    { request: true },
    { overrides: [{ future_condition: 0 }] },
    { overrides: [{ image: '0.1' }] },
    { longContext: { threshold: 100, input: 0, output: 0, cacheWrite: 1 } },
  ]) {
    const model = {
      ...explorerModel,
      metadata: { pricing: { prompt: '0', completion: '0', ...charge } },
    } as typeof explorerModel;
    expect(freeTokenPricing(model)).toBe(false);
  }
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

test('damaged legacy modalities and effort lists cannot claim capabilities or crash the profile', () => {
  const model = {
    ...explorerModel,
    supportedParameters: [],
    reasoning: { supported_efforts: 'high' },
    metadata: {
      inputModalities: 'image',
      outputModalities: true,
      created: false,
      controls: { reasoningEfforts: { high: true } },
      pricing: { prompt: '0', completion: '0', request: true },
    },
  } as unknown as typeof explorerModel;
  expect(reasoningCapability(model)).toBeNull();
  expect(exploreModels([model], { input: 'image' })).toEqual([]);
  const { container } = render(ModelDetails, { model, expanded: true });
  expect(container.textContent).not.toContain('Reasoning efforts:');
  expect(screen.getByText(/^Not reported:/).textContent).toContain('reasoning');
  expect(freeTokenPricing(model)).toBe(false);
});
