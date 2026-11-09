import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import ModelPicker from '../src/components/ModelPicker.svelte';
import ModelPickerHarness from './ModelPickerHarness.svelte';
import GenerationEditor from '../src/components/GenerationEditor.svelte';
import AssistantEditor from '../src/components/AssistantEditor.svelte';
import { normaliseModelChange, normaliseSettings } from '../src/lib/generation-settings';
import type { Assistant, Model } from '../src/lib/types';

afterEach(cleanup);

test.each(['openai', 'openrouter'] as const)(
  'cached %s models stay inspectable but pointer and Enter cannot select an unconfigured route',
  async (provider) => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    const onConfigureProviders = vi.fn();
    const model = models.find((entry) => entry.providerId === provider)!;
    const { rerender } = render(ModelPicker, {
      models,
      providerId: 'openai',
      modelId: models[0].id,
      configuredProviders: provider === 'openai' ? ['openrouter'] : ['openai'],
      onSelect,
      onConfigureProviders,
    });
    await user.click(screen.getByRole('button', { name: /^Choose model:/ }));
    const dialog = within(screen.getByRole('dialog', { name: 'Choose a model' }));
    const search = dialog.getByRole('textbox', { name: 'Search models' });
    await user.type(search, model.name);
    const row = dialog.getByRole('button', {
      name: new RegExp(`${model.name}.*Provider not configured`),
    });
    expect(row.getAttribute('aria-disabled')).toBe('true');
    await user.click(row);
    expect(dialog.getByRole('textbox', { name: 'Search models' })).toBeTruthy();
    await user.click(search);
    await user.keyboard('{Enter}');
    expect(onSelect).not.toHaveBeenCalled();
    // Credentials can change while a cached catalogue remains mounted.
    await rerender({ configuredProviders: ['openai', 'openrouter'] });
    expect(row.getAttribute('aria-disabled')).toBe('false');
    await rerender({ configuredProviders: [] });
    await user.click(dialog.getByRole('button', { name: 'Configure providers' }));
    expect(onConfigureProviders).toHaveBeenCalledOnce();
    expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
  },
);

const models: Model[] = [
  {
    providerId: 'openai',
    id: 'gpt-6.1-sol',
    name: 'GPT-6.1 Sol',
    contextLength: 1050000,
    promptPrice: '0.000002',
    completionPrice: '0.00001',
    supportedParameters: ['max_completion_tokens'],
    reasoning: { supported_efforts: ['low', 'medium', 'high'], mandatory: true },
    responsesCompatible: true,
    fetchedAt: '2026-09-30',
    metadata: {
      maxOutputTokens: 128000,
      controls: {
        maxOutput: true,
        reasoningEfforts: ['low', 'medium', 'high'],
        defaultReasoningEffort: 'medium',
      },
      pricing: { input: 2, cachedInput: 0.1, cacheWrite: 2.5, output: 10 },
      provenance: {
        kind: 'openai-documentation',
        confidence: 'documented',
        verifiedAt: '2026-09-30',
      },
    },
  },
  {
    providerId: 'openrouter',
    id: 'provider/luna',
    name: 'Luna',
    contextLength: 100000,
    promptPrice: '0.0000001',
    completionPrice: '0.0000005',
    supportedParameters: ['temperature', 'top_p', 'max_tokens'],
    reasoning: null,
    responsesCompatible: null,
    fetchedAt: '2026-09-30',
    metadata: {
      maxOutputTokens: 10000,
      controls: { temperature: { min: 0, max: 2 }, topP: { min: 0, max: 1 }, maxOutput: true },
      pricing: { prompt: '0.0000001', completion: '0.0000005' },
      provenance: {
        kind: 'openrouter-api',
        confidence: 'provider-reported',
        fetchedAt: '2026-09-30',
      },
    },
  },
  {
    providerId: 'openai',
    id: 'future-model',
    name: 'future-model',
    contextLength: null,
    promptPrice: null,
    completionPrice: null,
    supportedParameters: [],
    reasoning: null,
    responsesCompatible: null,
    fetchedAt: '2026-09-30',
    metadata: {
      provenance: { kind: 'openai-models-api', confidence: 'unknown', fetchedAt: '2026-09-30' },
    },
  },
];

test('pointer selection updates provider and model once, then closes the picker', async () => {
  const user = userEvent.setup();
  const onSelection = vi.fn();
  render(ModelPickerHarness, { models, onSelection });
  await user.click(screen.getByRole('button', { name: /Choose model: GPT-6.1 Sol/ }));
  const row = within(screen.getByRole('dialog', { name: 'Choose a model' })).getByRole('button', {
    name: /Luna OpenRouter/,
  });
  await user.click(row);
  expect(onSelection).toHaveBeenCalledExactlyOnceWith('openrouter', 'provider/luna');
  expect(screen.getByRole('button', { name: /Choose model: Luna/ })).toBeTruthy();
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
});

test('keyboard Enter, outside pointer and Escape preserve picker behaviour', async () => {
  const user = userEvent.setup();
  const onSelection = vi.fn();
  render(ModelPickerHarness, { models, onSelection });
  await user.click(screen.getByRole('button', { name: /Choose model: GPT-6.1 Sol/ }));
  expect(screen.getByText(/unverified OpenAI Direct models/)).toBeTruthy();
  await user.type(screen.getByRole('textbox', { name: 'Search models' }), 'future-model{Enter}');
  expect(onSelection).toHaveBeenCalledExactlyOnceWith('openai', 'future-model');
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
  await user.click(screen.getByRole('button', { name: /Choose model: future-model/ }));
  await user.keyboard('{Escape}');
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
  await user.click(screen.getByRole('button', { name: /Choose model: future-model/ }));
  await user.click(document.body);
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
});

test('searchable model dialog has button selection, arrow navigation and focus restoration', async () => {
  localStorage.removeItem('personal-chat-recent-models');
  const user = userEvent.setup();
  render(ModelPickerHarness, { models, onSelection: vi.fn() });
  const opener = screen.getByRole('button', { name: /Choose model: GPT-6.1 Sol/ });
  await user.click(opener);
  const dialog = screen.getByRole('dialog', { name: 'Choose a model' });
  expect(document.activeElement).toBe(
    within(dialog).getByRole('textbox', { name: 'Search models' }),
  );
  expect(within(dialog).queryByRole('combobox')).toBeNull();
  expect(within(dialog).queryByRole('listbox')).toBeNull();
  const selected = within(dialog).getByRole('button', { name: /GPT-6.1 Sol OpenAI Direct/ });
  expect(selected.getAttribute('aria-pressed')).toBe('true');
  const other = within(dialog).getByRole('button', { name: /Luna OpenRouter/ });
  expect(other.getAttribute('aria-pressed')).toBe('false');
  await user.keyboard('{ArrowDown}');
  expect(document.activeElement).toBe(selected);
  await user.keyboard('{ArrowUp}');
  expect(document.activeElement).toBe(other);
  await user.keyboard('{ArrowDown}');
  expect(document.activeElement).toBe(selected);
  within(dialog)
    .getByRole('button', { name: /Show 1 unverified/ })
    .focus();
  await user.keyboard('{Escape}');
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
  expect(document.activeElement).toBe(opener);
});

test('model controls change with the selected model and unknown models stay conservative', async () => {
  const { rerender } = render(GenerationEditor, {
    settings: {},
    model: models[0],
    onChange: vi.fn(),
  });
  expect(screen.getByLabelText('Reasoning effort')).toBeTruthy();
  expect(screen.getByText('Max output · Reasoning effort')).toBeTruthy();
  expect(screen.getByText(/verified OpenAI metadata registry/)).toBeTruthy();
  expect(screen.getByText(/Sampling controls are not exposed/)).toBeTruthy();
  expect(screen.getByText(/\$2\.00\/M input/)).toBeTruthy();
  expect(screen.queryByLabelText(/Temperature/)).toBeNull();
  await rerender({ settings: {}, model: models[1], onChange: vi.fn() });
  expect(screen.getByLabelText(/Temperature/)).toBeTruthy();
  expect(screen.getByText(/current OpenRouter catalogue metadata/)).toBeTruthy();
  expect(screen.queryByLabelText('Reasoning effort')).toBeNull();
  await rerender({ settings: {}, model: models[2], onChange: vi.fn() });
  expect(screen.queryByLabelText(/Temperature/)).toBeNull();
  expect(screen.queryByLabelText('Reasoning effort')).toBeNull();
  expect(screen.getByText(/Compatibility and pricing unverified/)).toBeTruthy();
});

test('switching models removes stale settings but preserves valid controls', () => {
  const previous = {
    temperature: 0.7,
    top_p: 0.8,
    max_completion_tokens: 500,
    reasoning: { effort: 'high' },
  };
  expect(normaliseSettings(previous, models[0])).toEqual({
    max_completion_tokens: 500,
    reasoning: { effort: 'high' },
  });
  expect(normaliseSettings(previous, models[1])).toEqual({
    temperature: 0.7,
    top_p: 0.8,
    max_completion_tokens: 500,
  });
  expect(normaliseSettings(previous, models[2])).toEqual({});
  expect(normaliseModelChange(previous, models[0], models[1])).toEqual({
    max_completion_tokens: 500,
  });
});

test.each([null, 'existing'])(
  'assistant %s immediately reflects a pointer-selected model',
  async (mode) => {
    const user = userEvent.setup();
    const onSave = vi.fn(async () => {});
    const assistant: Assistant | null =
      mode === null
        ? null
        : {
            id: 'a',
            name: 'Tutor',
            description: '',
            avatar: '',
            instructions: '',
            providerId: 'openai',
            modelId: 'gpt-6.1-sol',
            generationSettings: { reasoning: { effort: 'high' } },
            createdAt: '2026-09-30',
            updatedAt: '2026-09-30',
          };
    render(AssistantEditor, {
      assistant,
      models,
      configuredProviders: ['openai', 'openrouter'],
      onSave,
      onClose: vi.fn(),
    });
    if (mode === null) await user.type(screen.getByLabelText('Name'), 'Tutor');
    await user.click(screen.getByRole('button', { name: /Choose model: GPT-6.1 Sol/ }));
    await user.click(
      within(screen.getByRole('dialog', { name: 'Choose a model' })).getByRole('button', {
        name: /Luna OpenRouter/,
      }),
    );
    expect(screen.getByRole('button', { name: /Choose model: Luna/ })).toBeTruthy();
    expect(screen.getByLabelText(/Temperature/)).toBeTruthy();
    expect(screen.queryByLabelText('Reasoning effort')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Save assistant' }));
    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({
        providerId: 'openrouter',
        modelId: 'provider/luna',
        generationSettings: {},
      }),
    );
  },
);

test('the compact model label retains routing details and access to model settings', async () => {
  const user = userEvent.setup();
  const onSettings = vi.fn();
  render(ModelPicker, {
    models: [{ ...models[1], name: 'Anthropic: Claude example' }],
    configuredProviders: ['openrouter'],
    providerId: 'openrouter',
    modelId: models[1].id,
    onSelect: vi.fn(),
    onSettings,
  });
  const trigger = screen.getByRole('button', { name: 'Choose model: Claude example' });
  expect(trigger.textContent).not.toContain('Anthropic:');
  expect(trigger.title).toContain('Anthropic: Claude example · OpenRouter · provider/luna');
  expect(screen.queryByRole('button', { name: 'Model settings' })).toBeNull();
  await user.click(trigger);
  expect(screen.getByRole('button', { name: /Anthropic: Claude example OpenRouter/ })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Model settings' }));
  expect(onSettings).toHaveBeenCalledOnce();
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
  expect(document.activeElement).toBe(trigger);
});

test.each(['openai', 'openrouter'] as const)(
  'Assistant Editor blocks cached %s selections by pointer, row keyboard and search Enter',
  async (provider) => {
    const user = userEvent.setup();
    const onSave = vi.fn(async () => {});
    const unavailable = models.find((model) => model.providerId === provider)!;
    const available = models.find((model) => model.providerId !== provider)!;
    render(AssistantEditor, {
      assistant: null,
      models,
      configuredProviders: [available.providerId],
      onSave,
      onClose: vi.fn(),
    });
    await user.type(screen.getByLabelText('Name'), 'Tutor');
    const opener = screen.getByRole('button', { name: `Choose model: ${available.name}` });
    await user.click(opener);
    const search = screen.getByRole('textbox', { name: 'Search models' });
    await user.type(search, unavailable.id);
    const row = within(screen.getByRole('dialog', { name: 'Choose a model' })).getByRole('button', {
      name: new RegExp(`${unavailable.name}.*Provider not configured`),
    });
    const recent = localStorage.getItem('personal-chat-recent-models');
    await user.click(row);
    await user.keyboard('{Enter} ');
    await user.click(search);
    await user.keyboard('{Enter}');
    expect(row.getAttribute('aria-disabled')).toBe('true');
    expect(screen.getByRole('dialog', { name: 'Choose a model' })).toBeTruthy();
    expect(opener.getAttribute('aria-label')).toBe(`Choose model: ${available.name}`);
    expect(localStorage.getItem('personal-chat-recent-models')).toBe(recent);
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: 'Save assistant' }));
    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({ providerId: available.providerId, modelId: available.id }),
    );
  },
);

test('an existing unavailable assistant remains editable and retains its route and settings', async () => {
  const assistant: Assistant = {
    id: 'saved',
    name: 'Saved tutor',
    description: '',
    avatar: '',
    instructions: 'Keep these instructions.',
    providerId: 'openai',
    modelId: models[0].id,
    generationSettings: { reasoning: { effort: 'high' }, max_completion_tokens: 500 },
    createdAt: '2026-09-30',
    updatedAt: '2026-09-30',
  };
  const user = userEvent.setup();
  const onSave = vi.fn(async () => {});
  render(AssistantEditor, {
    assistant,
    models,
    configuredProviders: ['openrouter'],
    onSave,
    onClose: vi.fn(),
  });
  expect(screen.getByRole('button', { name: 'Choose model: GPT-6.1 Sol' })).toBeTruthy();
  await user.type(screen.getByLabelText('Description'), 'Edited offline');
  await user.click(screen.getByRole('button', { name: 'Save assistant' }));
  expect(onSave).toHaveBeenCalledWith(
    expect.objectContaining({
      id: assistant.id,
      description: 'Edited offline',
      instructions: assistant.instructions,
      providerId: assistant.providerId,
      modelId: assistant.modelId,
      generationSettings: assistant.generationSettings,
    }),
  );
});

test('a new assistant has no implicit route when every cached provider is unavailable', () => {
  render(AssistantEditor, {
    assistant: null,
    models,
    configuredProviders: [],
    onSave: vi.fn(),
    onClose: vi.fn(),
  });
  expect(screen.getByRole('button', { name: 'Choose model: Choose a model' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Save assistant' })).toHaveProperty('disabled', true);
});
