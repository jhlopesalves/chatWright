import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import ChatMessage from '../src/components/ChatMessage.svelte';
import SettingsEditor from '../src/components/SettingsEditor.svelte';
import UsagePanel from '../src/components/UsagePanel.svelte';
import ConversationActions from '../src/components/ConversationActions.svelte';
import {
  appearanceKey,
  applyAppearance,
  defaultAppearance,
  loadAppearance,
  saveAppearance,
} from '../src/lib/appearance';
import type { Conversation, Message, Model, Settings, UsageSummary } from '../src/lib/types';

beforeEach(() => {
  localStorage.clear();
  applyAppearance(defaultAppearance);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  applyAppearance(defaultAppearance);
});

const settings: Settings = {
  personalInstructions: 'Explain assumptions.',
  monthlyBudget: 30,
  hasOpenrouterKey: true,
  hasOpenaiKey: false,
};
const message: Message = {
  id: 'answer',
  conversationId: 'chat',
  role: 'assistant',
  content: 'An answer.',
  status: 'complete',
  createdAt: '2026-10-01T12:00:00Z',
  providerId: 'openrouter',
  modelId: 'provider/model',
  promptTokens: 4354,
  completionTokens: 851,
  reasoningTokens: 177,
  cachedInputTokens: 0,
  cacheWriteInputTokens: 4351,
  totalTokens: 5205,
  costUsd: 0.0192,
  serviceTier: null,
  reportedCostUsd: 0.0192,
  estimatedCostUsd: null,
  costSource: 'provider-reported',
  pricingSnapshot: null,
  position: 0,
  predecessorId: null,
  provenance: 'local',
  usageLocal: true,
  requestId: null,
  error: null,
};
const usage: UsageSummary = {
  promptTokens: 10000,
  completionTokens: 2000,
  reasoningTokens: 300,
  cachedInputTokens: 4000,
  cacheWriteInputTokens: 1000,
  costUsd: 14.82,
  reportedCostUsd: 12.42,
  estimatedCostUsd: 2.4,
  unknownCostCount: 1,
  byModel: [
    {
      providerId: 'openrouter',
      modelId: 'same-model',
      promptTokens: 5000,
      completionTokens: 1000,
      cachedInputTokens: 3000,
      cacheWriteInputTokens: 500,
      costUsd: 12.42,
      reportedCostUsd: 12.42,
      estimatedCostUsd: 0,
      unknownCostCount: 1,
    },
    {
      providerId: 'openai',
      modelId: 'same-model',
      promptTokens: 5000,
      completionTokens: 1000,
      cachedInputTokens: 1000,
      cacheWriteInputTokens: 500,
      costUsd: 2.4,
      reportedCostUsd: 0,
      estimatedCostUsd: 2.4,
      unknownCostCount: 0,
    },
  ],
};

test.each(['system', 'light', 'dark'] as const)(
  'applies and restores %s appearance without resolving it to another preference',
  (theme) => {
    const preferences = { theme, textSize: 'large' as const, contentWidth: 'wide' as const };
    expect(saveAppearance(preferences)).toBe(true);
    expect(document.documentElement.dataset.theme).toBe(theme);
    expect(document.documentElement.dataset.chatTextSize).toBe('large');
    expect(document.documentElement.dataset.chatWidth).toBe('wide');
    applyAppearance(defaultAppearance);
    applyAppearance(loadAppearance());
    expect(loadAppearance()).toEqual(preferences);
    expect(document.documentElement.dataset.theme).toBe(theme);
  },
);

test('damaged or restricted appearance storage cannot break the application', () => {
  localStorage.setItem(appearanceKey, '{broken');
  expect(loadAppearance()).toEqual(defaultAppearance);
  localStorage.setItem(
    appearanceKey,
    JSON.stringify({ theme: 'unknown', textSize: 'small', contentWidth: 'compact' }),
  );
  expect(loadAppearance()).toEqual({
    ...defaultAppearance,
    textSize: 'small',
    contentWidth: 'compact',
  });
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new Error('blocked');
  });
  expect(saveAppearance({ ...defaultAppearance, theme: 'dark' })).toBe(false);
  expect(document.documentElement.dataset.theme).toBe('dark');
});

test.each([
  { patch: {}, label: '$0.0192 reported' },
  {
    patch: {
      costSource: 'local-estimate' as const,
      reportedCostUsd: null,
      estimatedCostUsd: 0.0192,
      pricingSnapshot: {
        provenance: {
          kind: 'openai-documentation' as const,
          confidence: 'documented' as const,
          verifiedAt: '2026-09-30',
        },
      },
    },
    label: '~$0.0192 estimated',
  },
  {
    patch: { costSource: null, reportedCostUsd: null, estimatedCostUsd: null },
    label: 'Cost unknown',
  },
])(
  'message hides $label, route and tokens until Request details is opened',
  async ({ patch, label }) => {
    render(ChatMessage, { message: { ...message, ...patch } });
    expect(screen.queryByText(label)).toBeNull();
    expect(screen.queryByText('provider/model via OpenRouter')).toBeNull();
    expect(screen.queryByText(/4,354 in · 851 out/)).toBeNull();
    expect(document.querySelector('.request-details')).toBeNull();
    expect(screen.queryByText('Usage details')).toBeNull();
    expect(document.querySelector('details')).toBeNull();
    expect(document.body.textContent).not.toContain('0 cached');
    await userEvent.setup().click(screen.getByRole('button', { name: 'Request details' }));
    expect(screen.getByText(label)).toBeTruthy();
    expect(screen.getByText('provider/model via OpenRouter')).toBeTruthy();
    if (label.includes('reported')) expect(document.body.textContent).not.toContain('~');
    if (label.includes('estimated'))
      expect(screen.getByText(label).title).toContain('official OpenAI pricing');
    expect(screen.getByText(/4,354 in · 851 out/)).toBeTruthy();
    expect(screen.getByText(/177 reasoning/).title).toContain('4,351 cache-write input tokens');
    expect(screen.getByText('Cache-write input: 4,351')).toBeTruthy();
  },
);

test('zero reasoning and cache counters stay out of the footer', () => {
  render(ChatMessage, {
    message: { ...message, reasoningTokens: 0, cachedInputTokens: 0, cacheWriteInputTokens: 0 },
  });
  expect(screen.queryByText(/reasoning/)).toBeNull();
  expect(document.body.textContent).not.toContain('cache');
  expect(screen.getByRole('button', { name: 'Copy' })).toBeTruthy();
});

test('settings preferences persist immediately and leave provider/instruction drafts independent', async () => {
  const user = userEvent.setup();
  const onSave = vi.fn(async () => {});
  const onClose = vi.fn();
  const onRefresh = vi.fn(async () => {});
  render(SettingsEditor, {
    settings,
    onSave,
    onClose,
    onRefresh,
    onAppearanceChange: saveAppearance,
  });
  await user.click(screen.getByLabelText('Theme'));
  await user.click(screen.getByRole('option', { name: 'Dark', exact: true }));
  await user.click(screen.getByLabelText('Chat text size'));
  await user.click(screen.getByRole('option', { name: 'Large', exact: true }));
  await user.click(screen.getByLabelText('Chat content width'));
  await user.click(screen.getByRole('option', { name: 'Compact', exact: true }));
  expect(loadAppearance()).toEqual({ theme: 'dark', textSize: 'large', contentWidth: 'compact' });
  expect(screen.queryByRole('button', { name: 'Save changes' })).toBeNull();
  expect(onSave).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'Providers' }));
  expect(screen.getByText('Configured')).toBeTruthy();
  expect(screen.getByText('Not configured')).toBeTruthy();
  expect(
    (
      within(screen.getByRole('region', { name: 'OpenRouter settings' })).getByLabelText(
        'API key',
      ) as HTMLInputElement
    ).value,
  ).toBe('');
  await user.click(
    within(screen.getByRole('region', { name: 'OpenRouter settings' })).getByRole('button', {
      name: 'Refresh models',
    }),
  );
  expect(onRefresh).toHaveBeenCalledExactlyOnceWith('openrouter');
  expect(
    (
      within(screen.getByRole('region', { name: 'OpenAI Direct settings' })).getByRole('button', {
        name: 'Refresh models',
      }) as HTMLButtonElement
    ).disabled,
  ).toBe(true);
  await user.type(
    within(screen.getByRole('region', { name: 'OpenRouter settings' })).getByLabelText('API key'),
    'replacement-key',
  );
  await user.click(screen.getByRole('button', { name: 'Instructions' }));
  await user.type(screen.getByLabelText('Global personal instructions'), ' Be concise.');
  await user.click(screen.getByRole('button', { name: 'Budget' }));
  expect(screen.getByText(/provider-reported cost plus locally estimated cost/)).toBeTruthy();
  expect(document.body.textContent).not.toContain('reported USD costs only');
  expect(document.body.textContent).not.toContain('OpenAI Direct costs are unavailable');
  await user.click(screen.getByRole('button', { name: 'Save changes' }));
  expect(onSave).toHaveBeenCalledWith(
    'Explain assumptions. Be concise.',
    30,
    'replacement-key',
    null,
    'auto',
    3,
  );
  expect(loadAppearance().theme).toBe('dark');
});

test('closing appearance-only settings does not ask to discard persisted preferences', async () => {
  const user = userEvent.setup();
  const onClose = vi.fn();
  render(SettingsEditor, {
    settings,
    onSave: vi.fn(),
    onRefresh: vi.fn(),
    onClose,
    onAppearanceChange: saveAppearance,
  });
  await user.click(screen.getByLabelText('Theme'));
  await user.click(screen.getByRole('option', { name: 'Light', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Close', exact: true }));
  expect(onClose).toHaveBeenCalledOnce();
  expect(screen.queryByText('Discard unsaved changes?')).toBeNull();
  expect(loadAppearance().theme).toBe('light');
});

test('Settings exposes history and budget, excludes Usage, and guards unsaved settings before navigation', async () => {
  const user = userEvent.setup();
  const onClose = vi.fn();
  const onHistory = vi.fn();
  render(SettingsEditor, {
    settings,
    onClose,
    onHistory,
    onSave: vi.fn(),
    onRefresh: vi.fn(),
  });
  await user.click(screen.getByRole('button', { name: 'Instructions' }));
  await user.type(screen.getByLabelText('Global personal instructions'), ' Keep this draft.');
  await user.click(screen.getByRole('button', { name: 'Data & history' }));
  await user.click(screen.getByRole('button', { name: 'Archived conversations' }));
  expect(screen.getByText('Discard unsaved changes?')).toBeTruthy();
  expect(onHistory).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'Keep editing' }));
  await user.click(screen.getByRole('button', { name: 'Budget' }));
  expect(screen.queryByRole('button', { name: /Usage/ })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Data & history' }));
  await user.click(screen.getByRole('button', { name: 'All conversations' }));
  await user.click(screen.getByRole('button', { name: 'Discard changes' }));
  expect(onClose).toHaveBeenCalledOnce();
  expect(onHistory).toHaveBeenCalledWith(false);
});

test('dashboard shows cache breakdowns, estimates, unknown costs and budget progress by route', async () => {
  const user = userEvent.setup();
  render(UsagePanel, {
    conversation: usage,
    day: {
      ...usage,
      costUsd: 0,
      reportedCostUsd: 0,
      estimatedCostUsd: 0,
      byModel: [],
      unknownCostCount: 0,
    },
    month: usage,
    budget: 30,
    onClose: vi.fn(),
  });
  expect(screen.getByText('Cached input')).toBeTruthy();
  expect(screen.getByText('4,000')).toBeTruthy();
  expect(screen.getByText('Cache-write input')).toBeTruthy();
  const input = within(screen.getByRole('region', { name: 'Input tokens', exact: true }));
  const output = within(screen.getByRole('region', { name: 'Output tokens', exact: true }));
  expect(input.getByText('10,000')).toBeTruthy();
  expect(input.getByText('Cached input').tagName).toBe('DT');
  expect(input.getByText('Cache-write input').tagName).toBe('DT');
  expect(input.queryByText('Reasoning')).toBeNull();
  expect(output.getByText('2,000')).toBeTruthy();
  expect(output.getByText('Reasoning').tagName).toBe('DT');
  expect(output.queryByText('Cached input')).toBeNull();
  expect(screen.getByText('49% used')).toBeTruthy();
  expect((screen.getByRole('progressbar') as HTMLProgressElement).value).toBeCloseTo(49.4);
  expect(screen.getByText(/Budget view is incomplete/)).toBeTruthy();
  expect(screen.getByText(/includes local estimates/)).toBeTruthy();
  expect(screen.getByText('OpenRouter')).toBeTruthy();
  expect(screen.getByText('OpenAI Direct')).toBeTruthy();
  expect(document.body.textContent).not.toContain('$0.00 reported');
  expect(document.body.textContent).not.toContain('~$0.00 estimated');
  await user.click(screen.getByRole('button', { name: 'Today', exact: true }));
  expect(screen.getByText('No completed responses in this scope.')).toBeTruthy();
  expect(document.body.textContent).not.toContain('(UTC)');
});

test('token subdivisions are omitted when absent without hiding input and output totals', () => {
  const empty = {
    ...usage,
    reasoningTokens: 0,
    cachedInputTokens: 0,
    cacheWriteInputTokens: 0,
  };
  render(UsagePanel, {
    conversation: empty,
    day: empty,
    month: empty,
    budget: null,
    onClose: vi.fn(),
  });
  for (const name of ['Input tokens', 'Output tokens']) {
    const group = screen.getByRole('region', { name, exact: true });
    expect(group.querySelector('strong')).toBeTruthy();
    expect(group.querySelector('dl')).toBeNull();
  }
});

test('zero budget is defined without division by zero', () => {
  render(UsagePanel, { conversation: null, day: usage, month: usage, budget: 0, onClose: vi.fn() });
  expect(screen.getByRole('progressbar').getAttribute('aria-valuetext')).not.toMatch(
    /Infinity|NaN/,
  );
  expect(screen.getByText(/any accounted charge exceeds it/)).toBeTruthy();
});

test('conversation actions support keyboard navigation, focus restoration and outside close', async () => {
  const user = userEvent.setup();
  const onAction = vi.fn();
  const conversation: Conversation = {
    id: 'chat',
    title: 'Research',
    assistantId: null,
    folderId: null,
    pinned: false,
    archived: false,
    providerId: 'openrouter',
    modelId: 'model',
    generationSettings: {},
    createdAt: '',
    updatedAt: '',
  };
  render(ConversationActions, { conversation, pending: false, onAction });
  const trigger = screen.getByRole('button', { name: 'Conversation actions' });
  await user.click(trigger);
  expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Rename' }));
  await user.keyboard('{ArrowDown}{Enter}');
  expect(onAction).toHaveBeenCalledExactlyOnceWith('pin', conversation);
  expect(screen.queryByRole('menu')).toBeNull();
  expect(document.activeElement).toBe(trigger);
  await user.click(trigger);
  await user.keyboard('{End}');
  expect(document.activeElement).toBe(
    screen.getByRole('menuitem', { name: 'Delete conversation' }),
  );
  await user.keyboard('{Escape}');
  expect(document.activeElement).toBe(trigger);
  await user.click(trigger);
  await user.keyboard('{End}{ArrowUp}{Enter}');
  expect(onAction).toHaveBeenLastCalledWith('move', conversation);
  expect(document.activeElement).toBe(trigger);
  await user.click(trigger);
  await user.click(document.body);
  expect(screen.queryByRole('menu')).toBeNull();
});

test('an optional budget can be cleared while provider keys remain untouched', async () => {
  const user = userEvent.setup();
  const onSave = vi.fn(async () => {});
  render(SettingsEditor, { settings, onSave, onClose: vi.fn(), onRefresh: vi.fn() });
  await user.click(screen.getByRole('button', { name: 'Budget' }));
  await user.clear(screen.getByLabelText('Optional monthly budget in USD'));
  await user.click(screen.getByRole('button', { name: 'Save changes' }));
  expect(onSave).toHaveBeenCalledWith('Explain assumptions.', null, null, null, 'auto', 3);
});

test.each([
  { textSize: 'small' as const, contentWidth: 'compact' as const },
  { textSize: 'default' as const, contentWidth: 'comfortable' as const },
  { textSize: 'large' as const, contentWidth: 'wide' as const },
])('chat reading preferences apply and restore $textSize / $contentWidth', (choices) => {
  const preferences = { ...defaultAppearance, ...choices };
  saveAppearance(preferences);
  expect(document.documentElement.dataset.chatTextSize).toBe(choices.textSize);
  expect(document.documentElement.dataset.chatWidth).toBe(choices.contentWidth);
  expect(loadAppearance()).toEqual(preferences);
});

test('key removal is an explicit saved provider change and catalogue state is visible', async () => {
  const user = userEvent.setup();
  const onSave = vi.fn(async () => {});
  render(SettingsEditor, {
    settings,
    onSave,
    onClose: vi.fn(),
    onRefresh: vi.fn(),
    models: [
      {
        providerId: 'openrouter',
        id: 'model',
        name: 'Model',
        contextLength: null,
        promptPrice: null,
        completionPrice: null,
        supportedParameters: [],
        reasoning: null,
        responsesCompatible: null,
        fetchedAt: '2026-10-01T12:00:00Z',
        metadata: {},
      },
    ],
  });
  await user.click(screen.getByRole('button', { name: 'Providers', exact: true }));
  expect(screen.getByText(/1 model · Updated/)).toBeTruthy();
  await user.click(
    within(screen.getByRole('region', { name: 'OpenRouter settings' })).getByLabelText(
      'Remove saved key',
    ),
  );
  expect(
    (
      within(screen.getByRole('region', { name: 'OpenRouter settings' })).getByLabelText(
        'API key',
      ) as HTMLInputElement
    ).disabled,
  ).toBe(true);
  await user.click(screen.getByRole('button', { name: 'Save changes' }));
  expect(onSave).toHaveBeenCalledWith('Explain assumptions.', 30, '', null, 'auto', 3);
});

test('provider catalogue state updates when refreshed models arrive', async () => {
  const user = userEvent.setup();
  const props = {
    settings,
    onSave: vi.fn(),
    onClose: vi.fn(),
    onRefresh: vi.fn(),
    models: [] as Model[],
  };
  const view = render(SettingsEditor, props);
  await user.click(screen.getByRole('button', { name: 'Providers', exact: true }));
  expect(screen.getAllByText(/No models/)).toHaveLength(2);
  await view.rerender({
    ...props,
    models: [
      {
        providerId: 'openrouter',
        id: 'new-model',
        name: 'New model',
        contextLength: null,
        promptPrice: null,
        completionPrice: null,
        supportedParameters: [],
        reasoning: null,
        responsesCompatible: null,
        fetchedAt: '2026-10-01T12:00:00Z',
        metadata: {},
      },
    ],
  });
  expect(screen.getByText(/1 model · Updated/)).toBeTruthy();
  expect(screen.getAllByText(/No models/)).toHaveLength(1);
});

test('settings initially focus the dialog, trap Tab in both directions and protect dirty drafts', async () => {
  const user = userEvent.setup();
  const onClose = vi.fn();
  const onSave = vi.fn();
  render(SettingsEditor, { settings, onSave, onClose, onRefresh: vi.fn() });
  const dialog = screen.getByRole('dialog', { name: 'Settings' });
  await waitFor(() => expect(document.activeElement).toBe(dialog));
  const closeButtons = within(dialog).getAllByRole('button', { name: 'Close', exact: true });
  await user.tab({ shift: true });
  expect(closeButtons).toHaveLength(1);
  expect(dialog.querySelector('footer')).toBeNull();
  expect(document.activeElement).toBe(screen.getByLabelText('Chat content width'));
  await user.tab();
  expect(document.activeElement).toBe(closeButtons[0]);
  await user.click(screen.getByRole('button', { name: 'Instructions', exact: true }));
  const input = screen.getByLabelText('Global personal instructions');
  await user.type(input, ' Keep this draft.');
  expect(screen.getByRole('button', { name: 'Save changes' })).toHaveProperty('disabled', false);
  await user.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(screen.getByText('Discard unsaved changes?')).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Keep editing' }));
  await user.click(screen.getByRole('button', { name: 'Keep editing' }));
  await waitFor(() => expect(document.activeElement).toBe(dialog));
  expect(screen.getByLabelText('Global personal instructions')).toHaveProperty(
    'value',
    'Explain assumptions. Keep this draft.',
  );
  await user.clear(screen.getByLabelText('Global personal instructions'));
  await user.type(
    screen.getByLabelText('Global personal instructions'),
    settings.personalInstructions,
  );
  expect(screen.queryByRole('button', { name: 'Save changes' })).toBeNull();
  await user.keyboard('{Escape}');
  expect(onClose).toHaveBeenCalledOnce();
  expect(onSave).not.toHaveBeenCalled();
});

test.each(['Appearance', 'Providers', 'Web'])(
  'pristine %s has no footer or redundant Close',
  async (section) => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(SettingsEditor, { settings, onSave: vi.fn(), onRefresh: vi.fn(), onClose });
    await user.click(screen.getByRole('button', { name: section, exact: true }));
    const dialog = screen.getByRole('dialog', { name: 'Settings' });
    expect(dialog.querySelector('footer')).toBeNull();
    expect(within(dialog).getAllByRole('button', { name: 'Close', exact: true })).toHaveLength(1);
    await user.keyboard('{Escape}');
    expect(onClose).toHaveBeenCalledOnce();
  },
);

test.each(['Web', 'Instructions', 'Budget'])(
  'dirty %s exposes Cancel and Save changes, with the existing discard guard',
  async (section) => {
    const user = userEvent.setup();
    const onSave = vi.fn();
    const onClose = vi.fn();
    render(SettingsEditor, { settings, onSave, onRefresh: vi.fn(), onClose });
    await user.click(screen.getByRole('button', { name: section, exact: true }));
    if (section === 'Web') {
      await user.click(screen.getByLabelText('OpenRouter search engine'));
      await user.click(screen.getByRole('option', { name: 'Native', exact: true }));
    } else if (section === 'Instructions') {
      await user.type(screen.getByLabelText('Global personal instructions'), ' Changed.');
    } else {
      await user.clear(screen.getByLabelText('Optional monthly budget in USD'));
    }
    const footer = within(document.querySelector('.dialog footer') as HTMLElement);
    expect(footer.getAllByRole('button').map((el) => el.textContent)).toEqual([
      'Cancel',
      'Save changes',
    ]);
    await user.click(footer.getByRole('button', { name: 'Cancel' }));
    expect(onClose).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Keep editing' }));
    expect(screen.getByRole('button', { name: 'Save changes' })).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    await user.click(screen.getByRole('button', { name: 'Discard changes' }));
    expect(onClose).toHaveBeenCalledOnce();
    expect(onSave).not.toHaveBeenCalled();
  },
);

test('Web Advanced is keyboard accessible, initially closed and does not itself dirty Settings', async () => {
  const user = userEvent.setup();
  const onClose = vi.fn();
  render(SettingsEditor, { settings, onSave: vi.fn(), onRefresh: vi.fn(), onClose });
  await user.click(screen.getByRole('button', { name: 'Web', exact: true }));
  const advanced = screen.getByRole('button', { name: 'Advanced' });
  expect(advanced.getAttribute('aria-expanded')).toBe('false');
  expect(screen.queryByRole('region', { name: 'Advanced Web settings' })).toBeNull();
  expect(screen.queryByText(/may send search queries/)).toBeNull();
  advanced.focus();
  await user.keyboard('{Enter}');
  const region = screen.getByRole('region', { name: 'Advanced Web settings' });
  expect(advanced.getAttribute('aria-controls')).toBe(region.id);
  expect(advanced.getAttribute('aria-expanded')).toBe('true');
  expect(screen.getByText(/may send search queries/)).toBeTruthy();
  expect(screen.getByText(/separate per-call charges/)).toBeTruthy();
  await user.tab();
  const limit = screen.getByLabelText('Maximum web tool calls per response');
  expect(document.activeElement).toBe(limit);
  await user.keyboard('{Enter}{End}{Escape}');
  expect(onClose).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(limit);
  expect(screen.queryByRole('listbox')).toBeNull();
  expect(document.querySelector('.dialog footer')).toBeNull();
  await user.tab();
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Close', exact: true }));
  await user.click(advanced);
  expect(screen.queryByRole('region', { name: 'Advanced Web settings' })).toBeNull();
});

test('save remains disabled during provider refresh and saving; failed saves retain the dirty draft', async () => {
  const user = userEvent.setup();
  let finishRefresh!: () => void;
  let rejectSave!: (reason: Error) => void;
  const onSave = vi.fn(() => new Promise<void>((_, reject) => (rejectSave = reject)));
  const { rerender } = render(SettingsEditor, {
    settings,
    onSave,
    onClose: vi.fn(),
    onRefresh: () => new Promise<void>((resolve) => (finishRefresh = resolve)),
  });
  await user.click(screen.getByRole('button', { name: 'Providers', exact: true }));
  const provider = within(screen.getByRole('region', { name: 'OpenRouter settings' }));
  await user.type(provider.getByLabelText('API key'), 'new-key');
  await user.click(provider.getByRole('button', { name: 'Refresh models' }));
  await rerender({ refreshingProviders: ['openrouter'] });
  expect(screen.getByRole('button', { name: 'Save changes' })).toHaveProperty('disabled', true);
  finishRefresh();
  await rerender({ refreshingProviders: [] });
  await waitFor(() =>
    expect(screen.getByRole('button', { name: 'Save changes' })).toHaveProperty('disabled', false),
  );
  await user.click(screen.getByRole('button', { name: 'Save changes' }));
  expect(screen.getByRole('button', { name: 'Saving…' })).toHaveProperty('disabled', true);
  rejectSave(new Error('Save unavailable'));
  await screen.findByRole('alert');
  expect(provider.getByLabelText('API key')).toHaveProperty('value', 'new-key');
  expect(screen.getByRole('button', { name: 'Save changes' })).toHaveProperty('disabled', false);
});

test('concise provider status keeps the exact latest fetch timestamp accessible', async () => {
  const user = userEvent.setup();
  const now = new Date();
  const fetchedAt = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
    12,
    34,
    56,
  ).toISOString();
  const model: Model = {
    providerId: 'openrouter',
    id: 'm',
    name: 'M',
    contextLength: null,
    promptPrice: null,
    completionPrice: null,
    supportedParameters: [],
    reasoning: null,
    responsesCompatible: null,
    metadata: {},
    fetchedAt,
  };
  render(SettingsEditor, {
    settings,
    models: [model],
    onSave: vi.fn(),
    onClose: vi.fn(),
    onRefresh: vi.fn(),
  });
  await user.click(screen.getByRole('button', { name: 'Providers', exact: true }));
  const status = screen.getByText('1 model · Updated today');
  expect(status.title).toContain(fetchedAt);
  expect(status.title).toContain(new Date(fetchedAt).toLocaleString());
  expect(status.textContent).not.toMatch(/cached|fetched|12:34:56/);
});
