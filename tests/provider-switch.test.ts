import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import App from '../src/App.svelte';
import { api } from '../src/lib/api';
import { listen } from '@tauri-apps/api/event';
import { historyPage } from './history-fixture';
import type { Assistant } from '../src/lib/types';
import {
  webConversation,
  webMessage,
  webModel,
  directWebModel,
  webSettings,
  webUsage,
} from './web-fixtures';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../src/lib/api', () => ({
  api: Object.fromEntries(
    [
      'settings',
      'assistants',
      'conversations',
      'folders',
      'models',
      'quickChatRoute',
      'usage',
      'messagePage',
      'updateConversation',
      'refreshModels',
      'send',
      'stop',
      'beginOperation',
      'releaseOperation',
      'generationResult',
      'saveAssistant',
      'saveSettings',
      'startChat',
    ].map((name) => [name, vi.fn()]),
  ),
  errorText: (error: unknown) => String(error),
}));
const conversation = { ...webConversation, title: 'Saved conversation' };
const sameProviderModel = { ...webModel, id: 'second-router', name: 'Second router model' };
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.beginOperation).mockImplementation(async () => crypto.randomUUID());
  vi.mocked(api.releaseOperation).mockResolvedValue();
  localStorage.clear();
  vi.mocked(api.settings).mockResolvedValue(webSettings);
  vi.mocked(api.assistants).mockResolvedValue([]);
  vi.mocked(api.folders).mockResolvedValue([]);
  vi.mocked(api.conversations).mockResolvedValue([conversation]);
  const models = [webModel, sameProviderModel, directWebModel].map((model) => ({
    ...model,
    fetchedAt: new Date().toISOString(),
  }));
  vi.mocked(api.models).mockResolvedValue(models);
  vi.mocked(api.refreshModels).mockResolvedValue(models);
  vi.mocked(api.quickChatRoute).mockResolvedValue(['openrouter', webModel.id]);
  vi.mocked(api.usage).mockResolvedValue(webUsage);
  vi.mocked(api.messagePage).mockResolvedValue(
    historyPage([{ ...webMessage, conversationId: conversation.id }]),
  );
  vi.mocked(api.updateConversation).mockImplementation(async (_id, patch) => ({
    ...conversation,
    ...patch,
  }));
});
afterEach(cleanup);
async function selectModel(name: string, saved = true) {
  const user = userEvent.setup();
  render(App);
  if (saved)
    await user.click(await screen.findByRole('button', { name: conversation.title, exact: true }));
  else await user.click(await screen.findByRole('button', { name: 'New chat', exact: true }));
  await user.click(await screen.findByRole('button', { name: /^Choose model:/ }));
  await user.click(
    within(screen.getByRole('dialog', { name: 'Choose a model' })).getByRole('button', {
      name: new RegExp(name),
    }),
  );
  return user;
}
test('existing history requires explicit provider consent before persistence; accept updates once', async () => {
  const user = await selectModel('GPT-6.1 Sol');
  const dialog = await screen.findByRole('dialog', { name: 'Change provider' });
  expect(dialog.textContent).toContain('OpenRouter');
  expect(dialog.textContent).toContain('OpenAI Direct');
  expect(dialog.textContent).toContain('prior messages and attachments');
  expect(api.updateConversation).not.toHaveBeenCalled();
  await user.click(within(dialog).getByRole('button', { name: 'Change provider', exact: true }));
  await waitFor(() => expect(api.updateConversation).toHaveBeenCalledOnce());
  expect(api.updateConversation).toHaveBeenCalledWith(
    conversation.id,
    expect.objectContaining({ providerId: 'openai' }),
  );
});
test('cancelling provider change preserves conversation and route', async () => {
  const user = await selectModel('GPT-6.1 Sol');
  const dialog = await screen.findByRole('dialog', { name: 'Change provider' });
  await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(screen.getByRole('button', { name: /^Choose model: Web model/ })).toBeTruthy();
});
test('model changes within the provider need no confirmation', async () => {
  await selectModel('Second router model');
  await waitFor(() => expect(api.updateConversation).toHaveBeenCalledOnce());
  expect(screen.queryByRole('dialog', { name: 'Change provider' })).toBeNull();
});
test('persisted empty conversations need no confirmation', async () => {
  vi.mocked(api.messagePage).mockResolvedValue(historyPage([]));
  await selectModel('GPT-6.1 Sol');
  await waitFor(() => expect(api.updateConversation).toHaveBeenCalledOnce());
  expect(screen.queryByRole('dialog', { name: 'Change provider' })).toBeNull();
});
test('unsent conversations change provider locally without confirmation or persistence', async () => {
  await selectModel('GPT-6.1 Sol', false);
  expect(screen.queryByRole('dialog', { name: 'Change provider' })).toBeNull();
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(screen.getByRole('button', { name: /^Choose model: GPT-6.1 Sol/ })).toBeTruthy();
});

test('conversation route stays immutable through preflight and finalisation, then becomes editable', async () => {
  const user = userEvent.setup();
  let accept!: (result: Awaited<ReturnType<typeof api.send>>) => void;
  vi.mocked(api.send).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        accept = resolve;
      }),
  );
  const other = { ...conversation, id: 'other', title: 'Unrelated chat' };
  vi.mocked(api.conversations).mockResolvedValue([conversation, other]);
  render(App);
  await user.click(await screen.findByRole('button', { name: conversation.title, exact: true }));
  await user.type(screen.getByRole('textbox', { name: 'Message' }), 'question');
  await user.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() => expect(api.send).toHaveBeenCalledOnce());
  const picker = () => screen.getByRole('button', { name: /^Choose model:/ });
  expect(picker()).toHaveProperty('disabled', true);
  await user.click(picker());
  expect(screen.queryByRole('dialog', { name: 'Choose a model' })).toBeNull();
  expect(api.updateConversation).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: other.title, exact: true }));
  expect(picker()).toHaveProperty('disabled', false);
  await user.click(picker());
  await user.click(
    within(screen.getByRole('dialog', { name: 'Choose a model' })).getByRole('button', {
      name: /Second router model/,
    }),
  );
  expect(api.updateConversation).toHaveBeenCalledWith(
    other.id,
    expect.objectContaining({ modelId: sameProviderModel.id }),
  );
  await user.click(screen.getByRole('button', { name: conversation.title, exact: true }));
  const assistant = {
    ...webMessage,
    id: 'active-response',
    role: 'assistant' as const,
    status: 'partial' as const,
  };
  accept({ user: webMessage, assistant });
  await screen.findByText('Generating…');
  let finish!: (result: Awaited<ReturnType<typeof api.generationResult>>) => void;
  vi.mocked(api.generationResult).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const callback = vi.mocked(listen).mock.calls[0][1];
  const event = callback({
    event: 'chat-stream',
    id: 1,
    payload: {
      conversationId: conversation.id,
      messageId: assistant.id,
      done: true,
      delta: '',
      error: null,
    },
  });
  await screen.findByText('Saving response…');
  expect(picker()).toHaveProperty('disabled', true);
  finish({ conversation, message: { ...assistant, status: 'complete', content: 'answer' } });
  await event;
  await waitFor(() => expect(picker()).toHaveProperty('disabled', false));
});

test.each(['accept', 'cancel', 'escape', 'close'])(
  'Explorer preserves browsing across provider consent: %s',
  async (action) => {
    const user = userEvent.setup();
    render(App);
    await screen.findByRole('button', { name: /^Choose model:/ });
    await user.click(screen.getByRole('button', { name: 'Explore models', exact: true }));
    await user.type(screen.getByRole('searchbox'), 'GPT-6.1');
    await user.selectOptions(screen.getByLabelText('Provider', { exact: true }), 'openai');
    await user.selectOptions(screen.getByLabelText('Sort by'), 'context');
    await user.click(screen.getByLabelText('Tool calling'));
    await user.click(screen.getByRole('button', { name: 'Inspect GPT-6.1 Sol' }));
    const explorer = screen.getByRole('dialog', { name: 'Model Explorer' });
    const results = explorer.querySelector('.explorer-browse')!;
    const details = explorer.querySelector('.explorer-detail')!;
    results.scrollTop = 140;
    details.scrollTop = 80;
    const use = screen.getByRole('button', { name: 'Use in this conversation' });
    await user.click(use);
    const confirmation = await screen.findByRole('dialog', { name: 'Change provider' });
    expect(screen.queryByRole('dialog', { name: 'Model Explorer' })).toBeNull();
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(api.updateConversation).not.toHaveBeenCalled();
    if (action === 'escape') await user.keyboard('{Escape}');
    else
      await user.click(
        within(confirmation).getByRole('button', {
          name: action === 'accept' ? 'Change provider' : action === 'close' ? 'Close' : 'Cancel',
          exact: true,
        }),
      );
    if (action === 'accept') {
      await waitFor(() => expect(api.updateConversation).toHaveBeenCalledOnce());
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      expect(screen.getByRole('button', { name: /^Choose model: GPT-6.1 Sol/ })).toBeTruthy();
    } else {
      expect(await screen.findByRole('dialog', { name: 'Model Explorer' })).toBe(explorer);
      expect(api.updateConversation).not.toHaveBeenCalled();
      expect(screen.getByRole('searchbox')).toHaveProperty('value', 'GPT-6.1');
      expect(screen.getByLabelText('Provider', { exact: true })).toHaveProperty('value', 'openai');
      expect(screen.getByLabelText('Sort by')).toHaveProperty('value', 'context');
      expect(screen.getByLabelText('Tool calling')).toHaveProperty('checked', true);
      expect(
        screen.getByRole('button', { name: 'Inspect GPT-6.1 Sol' }).getAttribute('aria-pressed'),
      ).toBe('true');
      expect(results.scrollTop).toBe(140);
      expect(details.scrollTop).toBe(80);
      await waitFor(() => expect(document.activeElement).toBe(use));
      expect(explorer.closest('[inert]')).toBeNull();
      await user.click(screen.getByRole('button', { name: 'Close', exact: true }));
      expect(screen.queryByRole('dialog')).toBeNull();
    }
  },
);

test('App passes cached provider availability to the conversation picker and Explorer and offers provider settings', async () => {
  vi.mocked(api.settings).mockResolvedValue({ ...webSettings, hasOpenaiKey: false });
  const user = userEvent.setup();
  render(App);
  await user.click(await screen.findByRole('button', { name: /^Choose model:/ }));
  const picker = within(screen.getByRole('dialog', { name: 'Choose a model' }));
  await user.click(picker.getByRole('button', { name: /GPT-6.1 Sol.*Provider not configured/ }));
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(screen.queryByRole('dialog', { name: 'Change provider' })).toBeNull();
  await user.click(picker.getByRole('button', { name: 'Explore models' }));
  await user.click(screen.getByRole('button', { name: 'Inspect GPT-6.1 Sol' }));
  expect(screen.getByRole('button', { name: 'Use in this conversation' })).toHaveProperty(
    'disabled',
    true,
  );
  expect(screen.getByRole('button', { name: 'Start new chat' })).toHaveProperty('disabled', true);
  await user.click(screen.getByRole('button', { name: 'Configure providers' }));
  expect(await screen.findByRole('dialog', { name: 'Settings' })).toBeTruthy();
  expect(screen.getByRole('region', { name: 'OpenAI Direct settings' })).toBeTruthy();
  expect(screen.getAllByRole('dialog')).toHaveLength(1);
  await user.click(screen.getByRole('button', { name: 'Close', exact: true }));
  await user.click(screen.getByRole('button', { name: /^Choose model:/ }));
  await user.click(
    within(screen.getByRole('dialog', { name: 'Choose a model' })).getByRole('button', {
      name: 'Configure providers',
    }),
  );
  expect(await screen.findByRole('dialog', { name: 'Settings' })).toBeTruthy();
  expect(screen.getByRole('region', { name: 'OpenAI Direct settings' })).toBeTruthy();
  expect(screen.getAllByRole('dialog')).toHaveLength(1);
});

test('Explorer browsing leaves conversation untouched; new chat uses explicit route without changing remembered preference', async () => {
  const user = userEvent.setup();
  render(App);
  await screen.findByRole('button', { name: /^Choose model:/ });
  await user.click(screen.getByRole('button', { name: 'Explore models', exact: true }));
  await user.type(screen.getByRole('searchbox'), 'GPT-6.1');
  await user.click(screen.getByRole('button', { name: 'Inspect GPT-6.1 Sol' }));
  expect(api.updateConversation).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'Start new chat' }));
  expect(await screen.findByRole('button', { name: /^Choose model: GPT-6.1 Sol/ })).toBeTruthy();
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(screen.queryByRole('dialog', { name: 'Change provider' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'New chat', exact: true }));
  expect(await screen.findByRole('button', { name: /^Choose model: Web model/ })).toBeTruthy();
});

test.each(['openai', 'openrouter'] as const)(
  'unavailable %s assistant rejects a new chat without state changes, then works after provider configuration',
  async (providerId) => {
    const model = providerId === 'openai' ? directWebModel : webModel;
    const catalogue = [webModel, sameProviderModel, directWebModel].map((entry) => ({
      ...entry,
      fetchedAt: new Date().toISOString(),
      metadata: { ...entry.metadata, catalogueRevision: 1, controls: { maxOutput: true } },
    }));
    vi.mocked(api.models).mockResolvedValue(catalogue);
    vi.mocked(api.refreshModels).mockResolvedValue(catalogue);
    const assistant: Assistant = {
      id: 'saved-tutor',
      name: 'Saved tutor',
      description: '',
      avatar: '',
      instructions: 'Retain instructions',
      providerId,
      modelId: model.id,
      generationSettings: { max_completion_tokens: 500 },
      createdAt: '2026-10-04',
      updatedAt: '2026-10-04',
    };
    vi.mocked(api.assistants).mockResolvedValue([assistant]);
    vi.mocked(api.settings).mockResolvedValue({
      ...webSettings,
      hasOpenaiKey: providerId !== 'openai',
      hasOpenrouterKey: providerId !== 'openrouter',
    });
    vi.mocked(api.saveSettings).mockResolvedValue(webSettings);
    const user = userEvent.setup();
    render(App);
    const current = await screen.findByRole('button', { name: /^Choose model:/ });
    const currentLabel = current.getAttribute('aria-label');
    const draft = screen.getByRole('textbox', { name: 'Message' });
    await user.type(draft, 'Preserve my draft');
    const navigation = screen.getByRole('complementary', { name: 'Navigation' });
    const navigationBefore = navigation.textContent;
    const recent = localStorage.getItem('personal-chat-recent-models');
    const favourites = localStorage.getItem('personal-chat-favourite-models-v1');
    await user.click(screen.getByRole('button', { name: 'New conversation with Saved tutor' }));
    expect((await screen.findByRole('alert')).textContent).toContain('Settings → Providers');
    expect(screen.getByRole('alert').textContent).toContain(
      providerId === 'openai' ? 'OpenAI Direct' : 'OpenRouter',
    );
    expect(navigation.textContent).toBe(navigationBefore);
    expect(current.getAttribute('aria-label')).toBe(currentLabel);
    expect(draft).toHaveProperty('value', 'Preserve my draft');
    expect(localStorage.getItem('personal-chat-recent-models')).toBe(recent);
    expect(localStorage.getItem('personal-chat-favourite-models-v1')).toBe(favourites);
    expect(api.updateConversation).not.toHaveBeenCalled();
    expect(api.startChat).not.toHaveBeenCalled();
    expect(api.saveAssistant).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Edit assistant Saved tutor' }));
    const editor = within(screen.getByRole('dialog', { name: 'Edit assistant' }));
    await user.click(editor.getByRole('button', { name: `Choose model: ${model.name}` }));
    const picker = within(screen.getByRole('dialog', { name: 'Choose a model' }));
    await user.type(picker.getByRole('textbox', { name: 'Search models' }), model.id);
    const unavailable = picker.getByRole('button', { name: /Provider not configured/ });
    expect(unavailable.getAttribute('aria-disabled')).toBe('true');
    await user.click(unavailable);
    await user.keyboard('{Enter}');
    expect(screen.getByRole('dialog', { name: 'Choose a model' })).toBeTruthy();
    await user.click(picker.getByRole('button', { name: 'Configure providers' }));
    expect(await screen.findByRole('dialog', { name: 'Settings' })).toBeTruthy();
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    const region = within(
      screen.getByRole('region', {
        name: providerId === 'openai' ? 'OpenAI Direct settings' : 'OpenRouter settings',
      }),
    );
    await user.type(region.getByLabelText('API key'), 'synthetic-test-key');
    await user.click(screen.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await user.click(screen.getByRole('button', { name: 'New conversation with Saved tutor' }));
    expect(await screen.findByText('Unsaved · Saved tutor')).toBeTruthy();
    expect(screen.getByRole('button', { name: `Choose model: ${model.name}` })).toBeTruthy();
    expect(api.startChat).not.toHaveBeenCalled();
    expect(api.saveAssistant).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: /^Choose model:/ }));
    await user.click(screen.getByRole('button', { name: 'Model settings', exact: true }));
    expect(screen.getByLabelText('Max output tokens')).toHaveProperty('value', '500');
  },
);

test('Assistant Editor provider settings navigation honours unsaved changes', async () => {
  vi.mocked(api.settings).mockResolvedValue({ ...webSettings, hasOpenaiKey: false });
  const user = userEvent.setup();
  render(App);
  await screen.findByRole('button', { name: /^Choose model:/ });
  await user.click(screen.getByRole('button', { name: 'Add', exact: true }));
  await user.click(screen.getByRole('menuitem', { name: 'New assistant' }));
  await user.type(screen.getByLabelText('Name'), 'Unsaved tutor');
  const configure = async () => {
    await user.click(
      within(screen.getByRole('dialog', { name: 'New assistant' })).getByRole('button', {
        name: /^Choose model:/,
      }),
    );
    await user.click(screen.getByRole('button', { name: 'Configure providers' }));
    await screen.findByText('Discard unsaved changes?');
  };
  await configure();
  await user.click(screen.getByRole('button', { name: 'Keep editing' }));
  expect(screen.getByLabelText('Name')).toHaveProperty('value', 'Unsaved tutor');
  expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull();
  await configure();
  await user.click(screen.getByRole('button', { name: 'Discard changes' }));
  expect(await screen.findByRole('dialog', { name: 'Settings' })).toBeTruthy();
  expect(screen.getAllByRole('dialog')).toHaveLength(1);
});
