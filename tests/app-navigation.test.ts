import { historyPage } from './history-fixture';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { listen } from '@tauri-apps/api/event';
import App from '../src/App.svelte';
import { api } from '../src/lib/api';
import type {
  Assistant,
  Conversation,
  Folder,
  Message,
  Model,
  UsageSummary,
} from '../src/lib/types';

const storedHistory = vi.fn<(id: string) => Promise<Message[]>>();
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../src/lib/api', () => ({
  api: {
    refreshModels: vi.fn(),
    generationResult: vi.fn(),
    search: vi.fn(),
    attachmentPreview: vi.fn(),
    settings: vi.fn(),
    saveSettings: vi.fn(),
    assistants: vi.fn(),
    conversations: vi.fn(),
    folders: vi.fn(),
    models: vi.fn(),
    quickChatRoute: vi.fn(),
    usage: vi.fn(),
    messagePage: vi.fn(),
    startChat: vi.fn(),
    send: vi.fn(),
    stop: vi.fn(),
    beginOperation: vi.fn(),
    releaseOperation: vi.fn(),
    updateConversation: vi.fn(),
  },
  errorText: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));

const assistant: Assistant = {
  id: 'assistant-1',
  name: 'Statistics',
  description: '',
  avatar: '',
  instructions: 'Explain assumptions.',
  providerId: 'openrouter',
  modelId: 'model-1',
  generationSettings: { temperature: 0.3 },
  createdAt: '2026-09-01',
  updatedAt: '2026-09-01',
};
const existing: Conversation = {
  id: 'existing',
  title: 'Existing chat',
  assistantId: null,
  folderId: null,
  pinned: false,
  archived: false,
  providerId: 'openrouter',
  modelId: 'model-1',
  generationSettings: {},
  createdAt: '2026-09-20',
  updatedAt: '2026-09-20',
};
const model: Model = {
  providerId: 'openrouter',
  id: 'model-1',
  name: 'Model One',
  contextLength: null,
  promptPrice: null,
  completionPrice: null,
  supportedParameters: ['temperature'],
  reasoning: null,
  responsesCompatible: null,
  fetchedAt: '2026-09-20',
  metadata: {},
};
const usage: UsageSummary = {
  promptTokens: 0,
  completionTokens: 0,
  reasoningTokens: 0,
  cachedInputTokens: 0,
  cacheWriteInputTokens: 0,
  costUsd: 0,
  reportedCostUsd: 0,
  estimatedCostUsd: 0,
  unknownCostCount: 0,
  byModel: [],
};
const userMessage: Message = {
  id: 'user-1',
  conversationId: 'new-saved',
  role: 'user',
  content: 'Explain variance',
  status: 'complete',
  createdAt: '2026-09-20',
  providerId: null,
  modelId: null,
  promptTokens: null,
  completionTokens: null,
  reasoningTokens: null,
  costUsd: null,
  cachedInputTokens: null,
  cacheWriteInputTokens: null,
  totalTokens: null,
  serviceTier: null,
  reportedCostUsd: null,
  estimatedCostUsd: null,
  costSource: null,
  pricingSnapshot: null,
  position: 0,
  predecessorId: null,
  provenance: 'local',
  usageLocal: true,
  requestId: null,
  error: null,
};

beforeEach(() => {
  vi.mocked(api.refreshModels).mockImplementation(() => api.models());
  localStorage.clear();
  vi.clearAllMocks();
  vi.mocked(api.beginOperation).mockImplementation(async () => crypto.randomUUID());
  vi.mocked(api.releaseOperation).mockResolvedValue();
  vi.mocked(api.updateConversation).mockReset();
  vi.mocked(api.settings).mockResolvedValue({
    personalInstructions: '',
    monthlyBudget: null,
    hasOpenrouterKey: true,
    hasOpenaiKey: false,
  });
  vi.mocked(api.assistants).mockResolvedValue([assistant]);
  vi.mocked(api.conversations).mockResolvedValue([existing]);
  vi.mocked(api.folders).mockResolvedValue([]);
  vi.mocked(api.models).mockResolvedValue([model]);
  vi.mocked(api.quickChatRoute).mockResolvedValue(['openrouter', 'model-1']);
  vi.mocked(api.usage).mockResolvedValue(usage);
  storedHistory.mockResolvedValue([]);
  vi.mocked(api.messagePage).mockImplementation(async (id, input) =>
    historyPage(await storedHistory(id), input),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test('the application renders one navigation surface beside chat and keeps assistant chats pending until send', async () => {
  const user = userEvent.setup();
  const started: Conversation = {
    ...existing,
    id: 'new-saved',
    title: 'New conversation',
    assistantId: assistant.id,
    generationSettings: { temperature: 0.3 },
    updatedAt: '2026-09-21',
  };
  vi.mocked(api.startChat).mockImplementation(async () => {
    vi.mocked(api.conversations).mockResolvedValue([started, existing]);
    return { conversation: started, user: userMessage };
  });
  vi.mocked(api.send).mockResolvedValue({
    user: null,
    assistant: {
      ...userMessage,
      id: 'assistant-1',
      role: 'assistant',
      content: 'Variance measures spread.',
    },
  });

  render(App);
  await screen.findByRole('main');
  expect(document.querySelectorAll('.app-shell > aside')).toHaveLength(1);
  expect(document.querySelector('.conversation-sidebar')).toBeNull();
  expect(document.querySelector('.app-shell > main.chat-area')).toBeTruthy();
  expect(screen.getByRole('button', { name: /^Existing chat/ })).toBeTruthy();

  await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
  await user.click(screen.getByRole('button', { name: 'New conversation with Statistics' }));
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.conversations).toHaveBeenCalledTimes(1);
  expect(screen.getByRole('textbox', { name: 'Message' })).toBeTruthy();
  expect(document.querySelector('.chat-heading')?.textContent).toContain('Unsaved');
  expect(document.querySelector('.navigation [data-conversation-id^="pending:"]')).toBeNull();
  await user.type(screen.getByRole('textbox', { name: 'Message' }), 'Explain variance');
  await user.click(screen.getByRole('button', { name: 'Send' }));
  expect(api.startChat).toHaveBeenCalledWith(
    expect.objectContaining({
      assistantId: 'assistant-1',
      providerId: 'openrouter',
      modelId: 'model-1',
      generationSettings: { temperature: 0.3 },
    }),
    'Explain variance',
    [],
  );
  await waitFor(() =>
    expect(document.querySelector('.navigation [data-conversation-id="new-saved"]')).toBeTruthy(),
  );
});

test('folder assignment is available through conversation actions while the model toolbar stays compact', async () => {
  const user = userEvent.setup();
  vi.mocked(api.folders).mockResolvedValue([
    { id: 'university', name: 'University', createdAt: '' },
  ]);
  render(App);
  await screen.findByRole('main');
  expect(document.querySelector('.model-bar select')).toBeNull();
  expect(document.querySelector('.model-bar input[type="radio"]')).toBeNull();
  expect(screen.getByRole('button', { name: 'Expand folder University' })).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Model settings', exact: true })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
  expect(screen.getByRole('menuitem', { name: 'Rename' })).toBeTruthy();
  expect(screen.getByRole('menuitem', { name: 'Pin' })).toBeTruthy();
  expect(screen.getByRole('menuitem', { name: 'Archive' })).toBeTruthy();
  await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
  const dialog = screen.getByRole('dialog', { name: 'Move conversation' });
  expect(
    (within(dialog).getByRole('radio', { name: 'No folder' }) as HTMLInputElement).checked,
  ).toBe(true);
  expect(within(dialog).getByRole('radio', { name: 'University' })).toBeTruthy();
  await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
  await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
  expect(screen.getByRole('menuitem', { name: 'Delete conversation' })).toBeTruthy();
});

test('sidebar actions manage another chat without changing the selected conversation and restore through Settings history', async () => {
  const user = userEvent.setup();
  const other = { ...existing, id: 'other', title: 'Other chat' };
  vi.mocked(api.conversations).mockResolvedValue([existing, other]);
  vi.mocked(api.updateConversation).mockImplementation(async (id, patch) => ({
    ...other,
    id,
    ...patch,
  }));
  render(App);
  await screen.findByRole('main');
  await user.click(screen.getByRole('button', { name: 'Actions for Other chat' }));
  await user.click(screen.getByRole('menuitem', { name: 'Pin' }));
  await waitFor(() =>
    expect(api.updateConversation).toHaveBeenLastCalledWith('other', { pinned: true }),
  );
  expect(document.activeElement).toBe(
    screen.getByRole('button', { name: 'Other chat', exact: true }),
  );
  expect(
    screen.getByRole('button', { name: 'Existing chat', exact: true }).getAttribute('aria-current'),
  ).toBe('page');
  await user.click(screen.getByRole('button', { name: 'Actions for Other chat' }));
  await user.click(screen.getByRole('menuitem', { name: 'Archive' }));
  await waitFor(() =>
    expect(screen.queryByRole('button', { name: 'Other chat', exact: true })).toBeNull(),
  );
  expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'ChatWright' }));
  expect(document.querySelector('.chat-heading')?.textContent).toContain('Existing chat');
  await user.click(screen.getByRole('button', { name: 'Settings' }));
  await user.click(screen.getByRole('button', { name: 'Data & history' }));
  await user.click(screen.getByRole('button', { name: 'Archived conversations' }));
  expect(screen.getByRole('button', { name: 'Other chat', exact: true })).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole('heading', { name: 'All conversations' }));
  await user.click(screen.getByRole('button', { name: 'Actions for Other chat' }));
  await user.click(screen.getByRole('menuitem', { name: 'Restore' }));
  await waitFor(() =>
    expect(api.updateConversation).toHaveBeenLastCalledWith('other', { archived: false }),
  );
  expect(document.querySelector('.chat-heading')?.textContent).toContain('Existing chat');
  await user.click(screen.getByRole('button', { name: 'Back to navigation' }));
  expect(screen.getByRole('button', { name: 'Other chat', exact: true })).toBeTruthy();
});

test('opening Usage beside Settings keeps the background inert and restores its opener', async () => {
  const user = userEvent.setup();
  render(App);
  await screen.findByRole('main');
  // jsdom has no inert implementation; establish the browser's initial value.
  (document.querySelector('.app-shell') as HTMLElement).inert = false;
  const opener = screen.getByRole('button', { name: 'Usage', exact: true });
  expect(opener.parentElement).toBe(screen.getByRole('button', { name: 'Settings' }).parentElement);
  await user.click(opener);
  const usageDialog = await screen.findByRole('dialog', { name: 'Usage and cost' });
  await waitFor(() => expect(document.querySelector('.app-shell')).toHaveProperty('inert', true));
  expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull();
  await user.click(within(usageDialog).getByRole('button', { name: 'Close' }));
  await waitFor(() => expect(document.querySelector('.app-shell')).toHaveProperty('inert', false));
  expect(document.activeElement).toBe(opener);
});

const folders: Folder[] = [
  { id: 'university', name: 'University', createdAt: '' },
  { id: 'career', name: 'Career', createdAt: '' },
  { id: 'coding', name: 'Coding', createdAt: '' },
];

test.each([
  { from: null, to: 'university', initial: 'No folder', destination: 'University' },
  { from: 'university', to: 'career', initial: 'University', destination: 'Career' },
  { from: 'university', to: null, initial: 'University', destination: 'No folder' },
])(
  'moving $initial -> $destination preserves the open conversation and updates sidebar projections',
  async ({ from, to, initial, destination }) => {
    const user = userEvent.setup();
    const conversation = {
      ...existing,
      assistantId: assistant.id,
      folderId: from,
      generationSettings: { temperature: 0.3 },
    };
    const other = { ...existing, id: 'other', title: 'Other chat' };
    const storedMessage = {
      ...userMessage,
      conversationId: existing.id,
      content: 'Keep this message.',
    };
    vi.mocked(api.conversations).mockResolvedValue([conversation, other]);
    vi.mocked(api.folders).mockResolvedValue(folders);
    storedHistory.mockResolvedValue([storedMessage]);
    vi.mocked(api.updateConversation).mockResolvedValue({
      ...conversation,
      folderId: to,
      updatedAt: '2026-10-01',
    });
    const view = render(App);
    await screen.findByRole('main');
    await user.click(screen.getByRole('button', { name: 'Expand assistant Statistics' }));
    for (const folder of folders)
      await user.click(screen.getByRole('button', { name: `Expand folder ${folder.name}` }));
    const folderGroup = (name: string) =>
      screen
        .getByRole('button', { name: `Collapse folder ${name}` })
        .closest('.nav-container') as HTMLElement;
    const assistantGroup = screen
      .getByRole('button', { name: 'Collapse assistant Statistics' })
      .closest('.nav-container') as HTMLElement;
    const messageList = view.container.querySelector('.message-list');
    const messageCalls = vi.mocked(api.messagePage).mock.calls.length;

    await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
    await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
    const dialog = screen.getByRole('dialog', { name: 'Move conversation' });
    expect(within(dialog).getAllByRole('radio')).toHaveLength(folders.length + 1);
    expect((within(dialog).getByRole('radio', { name: initial }) as HTMLInputElement).checked).toBe(
      true,
    );
    expect(
      (within(dialog).getByRole('button', { name: 'Move', exact: true }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    await user.click(within(dialog).getByRole('radio', { name: destination }));
    expect(api.updateConversation).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole('button', { name: 'Move', exact: true }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Move conversation' })).toBeNull(),
    );
    expect(api.updateConversation).toHaveBeenCalledExactlyOnceWith(existing.id, { folderId: to });

    for (const folder of folders) {
      const reference = within(folderGroup(folder.name)).queryByRole('button', {
        name: 'Existing chat',
        exact: true,
      });
      if (folder.id === to) expect(reference?.getAttribute('aria-current')).toBe('page');
      else expect(reference).toBeNull();
    }
    expect(
      within(assistantGroup)
        .getByRole('button', { name: 'Existing chat', exact: true })
        .getAttribute('aria-current'),
    ).toBe('page');
    const recents = within(view.container.querySelector('#recent-nav') as HTMLElement);
    expect(view.container.querySelectorAll('#recent-nav .conversation-nav-item')).toHaveLength(2);
    expect(recents.getAllByRole('button', { name: /^Actions for / })).toHaveLength(2);
    expect(
      recents.getByRole('button', { name: /^Existing chat/ }).getAttribute('aria-current'),
    ).toBe('page');
    expect(view.container.querySelector('.chat-heading')?.textContent).toContain('Existing chat');
    expect(view.container.querySelector('.message-list')).toBe(messageList);
    expect(screen.getByText('Keep this message.')).toBeTruthy();
    expect(api.messagePage).toHaveBeenCalledTimes(messageCalls);
    expect(api.conversations).toHaveBeenCalledTimes(1);
    expect(api.startChat).not.toHaveBeenCalled();
    expect(api.send).not.toHaveBeenCalled();
    expect(document.querySelector('.model-bar select')).toBeNull();

    // Reopening reads the updated record rather than a separate folder-specific chat.
    await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
    await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
    expect((screen.getByRole('radio', { name: destination }) as HTMLInputElement).checked).toBe(
      true,
    );
  },
);

test('cancelling a changed folder selection leaves the conversation untouched and restores focus', async () => {
  const user = userEvent.setup();
  vi.mocked(api.folders).mockResolvedValue(folders);
  render(App);
  await screen.findByRole('main');
  const trigger = screen.getByRole('button', { name: 'Conversation actions' });
  await user.click(trigger);
  await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
  await user.click(screen.getByRole('radio', { name: 'Career' }));
  await user.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(trigger);
  await user.click(trigger);
  await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
  expect((screen.getByRole('radio', { name: 'No folder' }) as HTMLInputElement).checked).toBe(true);
  await user.keyboard('{Escape}');
  expect(screen.queryByRole('dialog', { name: 'Move conversation' })).toBeNull();
  expect(api.updateConversation).not.toHaveBeenCalled();
});

test('an empty folder list explains how to create a folder and retains No folder', async () => {
  const user = userEvent.setup();
  render(App);
  await screen.findByRole('main');
  await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
  await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
  expect(screen.getByText('No folders exist yet. Create a folder from the sidebar.')).toBeTruthy();
  expect(screen.getAllByRole('radio')).toHaveLength(1);
  expect((screen.getByRole('radio', { name: 'No folder' }) as HTMLInputElement).checked).toBe(true);
  expect(
    (screen.getByRole('button', { name: 'Move', exact: true }) as HTMLButtonElement).disabled,
  ).toBe(true);
  expect(api.updateConversation).not.toHaveBeenCalled();
});

test('a failed move retains the original sidebar membership and lets the user retry', async () => {
  const user = userEvent.setup();
  vi.mocked(api.folders).mockResolvedValue(folders);
  vi.mocked(api.updateConversation)
    .mockRejectedValueOnce(new Error('Could not move conversation.'))
    .mockResolvedValueOnce({ ...existing, folderId: 'career' });
  render(App);
  await screen.findByRole('main');
  await user.click(screen.getByRole('button', { name: 'Expand folder Career' }));
  const group = screen
    .getByRole('button', { name: 'Collapse folder Career' })
    .closest('.nav-container') as HTMLElement;
  await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
  await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
  await user.click(screen.getByRole('radio', { name: 'Career' }));
  await user.click(screen.getByRole('button', { name: 'Move', exact: true }));
  expect(await screen.findByRole('alert')).toHaveProperty(
    'textContent',
    'Could not move conversation.',
  );
  expect(within(group).queryByRole('button', { name: 'Existing chat' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Move', exact: true }));
  expect(await within(group).findByRole('button', { name: 'Existing chat' })).toBeTruthy();
  expect(screen.queryByRole('dialog', { name: 'Move conversation' })).toBeNull();
});

test('folder movement preserves pinned and archived states', async () => {
  const user = userEvent.setup();
  const archived = { ...existing, pinned: true, archived: true, folderId: 'university' };
  vi.mocked(api.conversations).mockResolvedValue([archived]);
  vi.mocked(api.folders).mockResolvedValue(folders);
  vi.mocked(api.updateConversation).mockResolvedValue({ ...archived, folderId: 'coding' });
  render(App);
  await screen.findByRole('main');
  expect(screen.queryByRole('button', { name: 'Archived conversations' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Settings' }));
  await user.click(screen.getByRole('button', { name: 'Data & history' }));
  await user.click(screen.getByRole('button', { name: 'Archived conversations' }));
  expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull();
  await user.click(screen.getByRole('button', { name: /^Existing chat/ }));
  await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
  await user.click(screen.getByRole('menuitem', { name: 'Move to folder…' }));
  await user.click(screen.getByRole('radio', { name: 'Coding' }));
  await user.click(screen.getByRole('button', { name: 'Move', exact: true }));
  await waitFor(() =>
    expect(screen.queryByRole('dialog', { name: 'Move conversation' })).toBeNull(),
  );
  await user.click(screen.getByRole('button', { name: 'Conversation actions' }));
  expect(screen.getByRole('menuitem', { name: 'Unpin' })).toBeTruthy();
  expect(screen.getByRole('menuitem', { name: 'Restore' })).toBeTruthy();
  expect(api.updateConversation).toHaveBeenCalledExactlyOnceWith(existing.id, {
    folderId: 'coding',
  });
  expect(screen.getByRole('button', { name: /^Existing chat/ }).getAttribute('aria-current')).toBe(
    'page',
  );
});

test('Stop follows the selected conversation stream and completion restores Send and retry', async () => {
  const user = userEvent.setup();
  const other = { ...existing, id: 'other', title: 'Other chat' };
  const sentUser = { ...userMessage, conversationId: existing.id };
  const partial: Message = {
    ...sentUser,
    id: 'streaming-response',
    role: 'assistant',
    status: 'partial',
    content: '',
  };
  vi.mocked(api.conversations).mockResolvedValue([existing, other]);
  vi.mocked(api.send).mockResolvedValue({ user: sentUser, assistant: partial });
  vi.mocked(api.stop).mockResolvedValue();

  render(App);
  await screen.findByRole('main');
  await user.type(screen.getByRole('textbox', { name: 'Message' }), 'Explain variance');
  await user.click(screen.getByRole('button', { name: 'Send', exact: true }));
  expect(await screen.findByRole('button', { name: 'Stop', exact: true })).toBeTruthy();
  expect(screen.getByRole('button', { name: /^Choose model:/ })).toHaveProperty('disabled', true);
  expect(screen.queryByRole('button', { name: 'Retry response' })).toBeNull();

  storedHistory.mockImplementation(async (id) => (id === existing.id ? [sentUser, partial] : []));
  await user.click(screen.getByRole('button', { name: /^Other chat/ }));
  expect(await screen.findByRole('button', { name: 'Send', exact: true })).toBeTruthy();
  expect(screen.getByRole('button', { name: /^Choose model:/ })).toHaveProperty('disabled', false);
  await user.click(screen.getByRole('button', { name: /^Existing chat/ }));
  await user.click(await screen.findByRole('button', { name: 'Stop', exact: true }));
  expect(api.stop).toHaveBeenCalledExactlyOnceWith(existing.id, expect.any(String));

  // Cancellation remains active until the backend publishes its terminal event.
  expect(screen.getByRole('button', { name: 'Stop', exact: true })).toBeTruthy();
  vi.mocked(api.generationResult).mockResolvedValue({
    conversation: existing,
    message: { ...partial, error: 'Stopped by user' },
  });
  const onStream = vi.mocked(listen).mock.calls[0][1];
  await onStream({
    event: 'chat-stream',
    id: 1,
    payload: {
      conversationId: existing.id,
      messageId: partial.id,
      delta: '',
      done: true,
      error: 'Stopped by user',
    },
  });
  expect(await screen.findByRole('button', { name: 'Send', exact: true })).toBeTruthy();
  expect(await screen.findByRole('button', { name: 'Retry response' })).toBeTruthy();
  expect(screen.getByRole('button', { name: /^Choose model:/ })).toHaveProperty('disabled', false);
  expect(screen.queryByRole('alert')).toBeNull();
});

test('desktop renders only the sidebar collapse control, restores its header opener and preserves Ctrl/Cmd+B', async () => {
  const user = userEvent.setup();
  render(App);
  await screen.findByRole('main');
  expect(screen.queryByRole('button', { name: 'Toggle navigation' })).toBeNull();
  const collapse = screen.getByRole('button', { name: 'Collapse sidebar' });
  expect(collapse.getAttribute('aria-controls')).toBe('navigation-sidebar');
  expect(collapse.getAttribute('aria-expanded')).toBe('true');
  await user.click(collapse);
  const opener = screen.getByRole('button', { name: 'Toggle navigation' });
  expect(opener.getAttribute('aria-expanded')).toBe('false');
  expect(document.activeElement).toBe(opener);
  await user.keyboard('{Control>}b{/Control}');
  expect(screen.queryByRole('button', { name: 'Toggle navigation' })).toBeNull();
  expect(document.activeElement).toBe(collapse);
  await user.keyboard('{Meta>}b{/Meta}');
  expect(await screen.findByRole('button', { name: 'Toggle navigation' })).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Toggle navigation' }));
  await user.click(screen.getByRole('button', { name: 'Settings', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Data & history' }));
  await user.click(screen.getByRole('button', { name: 'All conversations' }));
  expect(screen.queryByRole('button', { name: 'Toggle navigation' })).toBeNull();
  await user.click(screen.getByRole('button', { name: 'Collapse sidebar' }));
  await user.click(screen.getByRole('button', { name: 'Toggle navigation' }));
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Collapse sidebar' }));
});

test('narrow navigation toggle remains rendered in both closed and open drawer states', async () => {
  const user = userEvent.setup();
  vi.stubGlobal('innerWidth', 390);
  vi.stubGlobal(
    'matchMedia',
    vi.fn(() => ({ matches: true })),
  );
  render(App);
  await screen.findByRole('main');
  const opener = screen.getByRole('button', { name: 'Toggle navigation' });
  expect(opener.getAttribute('aria-expanded')).toBe('false');
  await user.click(opener);
  expect(opener.getAttribute('aria-expanded')).toBe('true');
  expect(opener.isConnected).toBe(true);
  expect(document.querySelector('.chat-area')).toHaveProperty('inert', true);
  await user.keyboard('{Escape}');
  expect(opener.getAttribute('aria-expanded')).toBe('false');
  expect(document.activeElement).toBe(opener);
  // Resizing into desktop restores the single-control desktop contract.
  vi.stubGlobal('innerWidth', 1440);
  await fireEvent.resize(window);
  expect(screen.queryByRole('button', { name: 'Toggle navigation' })).toBeNull();
});

test('saving dirty Settings persists Web values, closes the dialog and reopens pristine', async () => {
  const user = userEvent.setup();
  vi.mocked(api.saveSettings).mockResolvedValue({
    personalInstructions: '',
    monthlyBudget: null,
    hasOpenrouterKey: true,
    hasOpenaiKey: false,
    openrouterSearchEngine: 'parallel',
    maxWebToolCalls: 5,
  });
  render(App);
  await screen.findByRole('main');
  await user.click(screen.getByRole('button', { name: 'Settings', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Web', exact: true }));
  await user.click(screen.getByLabelText('OpenRouter search engine'));
  await user.click(screen.getByRole('option', { name: 'Parallel', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Advanced', exact: true }));
  await user.click(screen.getByLabelText('Maximum web tool calls per response'));
  await user.click(screen.getByRole('option', { name: '5', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Save changes' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
  expect(api.saveSettings).toHaveBeenCalledExactlyOnceWith('', null, null, null, 'parallel', 5);
  await user.click(screen.getByRole('button', { name: 'Settings', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Web', exact: true }));
  expect(screen.getByLabelText('OpenRouter search engine').textContent).toContain('Parallel');
  expect(document.querySelector('.dialog footer')).toBeNull();
  expect(screen.getByRole('button', { name: 'Advanced' }).getAttribute('aria-expanded')).toBe(
    'false',
  );
});
