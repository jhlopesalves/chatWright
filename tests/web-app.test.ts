import { historyPage } from './history-fixture';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { listen } from '@tauri-apps/api/event';
import App from '../src/App.svelte';
import { api } from '../src/lib/api';
import type { Conversation, Message, StreamEvent } from '../src/lib/types';
import {
  webSettings,
  webModel,
  incompatibleWebModel,
  webConversation,
  offConversation,
  webMessage,
  webUsage,
} from './web-fixtures';

const storedHistory = vi.fn<(id: string) => Promise<Message[]>>();
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../src/lib/api', () => ({
  api: Object.fromEntries(
    [
      'refreshModels',
      'generationResult',
      'search',
      'attachmentPreview',
      'settings',
      'assistants',
      'conversations',
      'folders',
      'models',
      'quickChatRoute',
      'usage',
      'messagePage',
      'startChat',
      'send',
      'stop',
      'beginOperation',
      'releaseOperation',
      'updateConversation',
      'ingestAttachment',
      'discardAttachments',
      'attachmentImage',
    ].map((name) => [name, vi.fn()]),
  ),
  errorText: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));

let conversations: Conversation[];
const userMessage = (conversationId: string): Message => ({
  ...webMessage,
  id: 'user',
  conversationId,
  role: 'user',
  content: 'Continue',
  web: null,
  providerId: null,
  modelId: null,
  costUsd: null,
  reportedCostUsd: null,
});

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(api.beginOperation).mockImplementation(async () => crypto.randomUUID());
  vi.mocked(api.releaseOperation).mockResolvedValue();
  vi.mocked(api.refreshModels).mockImplementation(() => api.models());
  localStorage.clear();
  conversations = [webConversation, offConversation].map((chat) => ({ ...chat }));
  vi.mocked(api.settings).mockResolvedValue({ ...webSettings, hasOpenaiKey: false });
  vi.mocked(api.assistants).mockResolvedValue([]);
  vi.mocked(api.conversations).mockImplementation(async () => [...conversations]);
  vi.mocked(api.folders).mockResolvedValue([]);
  vi.mocked(api.models).mockResolvedValue([webModel, incompatibleWebModel]);
  vi.mocked(api.quickChatRoute).mockResolvedValue(['openrouter', webModel.id]);
  vi.mocked(api.usage).mockResolvedValue(webUsage);
  storedHistory.mockResolvedValue([]);
  vi.mocked(api.messagePage).mockImplementation(async (id, input) =>
    historyPage(await storedHistory(id), input),
  );
  vi.mocked(api.updateConversation).mockImplementation(async (id, patch) => {
    const index = conversations.findIndex((chat) => chat.id === id);
    conversations[index] = { ...conversations[index], ...patch } as Conversation;
    return conversations[index];
  });
  vi.mocked(api.send).mockImplementation(async (id, _content, retry) => ({
    user: retry ? null : userMessage(id),
    assistant: {
      ...webMessage,
      id: 'streaming-answer',
      conversationId: id,
      content: '',
      status: 'partial',
      web: null,
    },
  }));
  vi.mocked(api.stop).mockResolvedValue();
});
afterEach(() => cleanup());

async function openApp() {
  render(App);
  await screen.findByRole('button', { name: 'Remove Web', exact: true });
  return userEvent.setup({ applyAccept: false });
}

async function emitStream(event: Partial<StreamEvent>) {
  const handler = vi.mocked(listen).mock.calls[0][1] as (event: {
    payload: StreamEvent;
  }) => Promise<void>;
  await handler({
    payload: {
      conversationId: webConversation.id,
      messageId: 'streaming-answer',
      delta: '',
      done: false,
      error: null,
      ...event,
    },
  });
}

test('saved web mode loads, patches independently of sending and survives navigation', async () => {
  const u = await openApp();
  await u.click(screen.getByRole('button', { name: 'Remove Web' }));
  await waitFor(() =>
    expect(api.updateConversation).toHaveBeenCalledWith(webConversation.id, { webMode: 'off' }),
  );
  await u.click(screen.getByRole('button', { name: 'Ordinary chat', exact: true }));
  expect(screen.getByRole('button', { name: 'Add files or choose a mode' })).toBeTruthy();
  await u.click(screen.getByRole('button', { name: 'Web research', exact: true }));
  expect(screen.getByRole('button', { name: 'Add files or choose a mode' })).toBeTruthy();
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.send).not.toHaveBeenCalled();
});

test('a lazy new chat persists its selected Auto mode only on first Send', async () => {
  const u = await openApp();
  await u.click(screen.getByRole('button', { name: /New chat/ }));
  await u.click(screen.getByRole('button', { name: 'Add files or choose a mode' }));
  await u.click(screen.getByRole('menuitemcheckbox', { name: /^Web/ }));
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.send).not.toHaveBeenCalled();
  const created = {
    ...offConversation,
    id: 'created',
    title: 'New web chat',
    webMode: 'auto' as const,
  };
  vi.mocked(api.startChat).mockImplementation(async () => {
    conversations.unshift(created);
    return { conversation: created, user: userMessage(created.id) };
  });
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Latest documentation');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() =>
    expect(api.startChat).toHaveBeenCalledWith(
      expect.objectContaining({ webMode: 'auto' }),
      'Latest documentation',
      [],
    ),
  );
  expect(api.send).toHaveBeenCalledWith(
    created.id,
    'Latest documentation',
    true,
    [],
    [],
    undefined,
    expect.any(String),
  );
});

test('choosing an incompatible model keeps Auto visible and blocks Send until explicitly Off', async () => {
  const u = await openApp();
  await u.click(screen.getByRole('button', { name: /Choose model: Web model/ }));
  await u.click(screen.getByRole('button', { name: /^Text model.*OpenRouter/ }));
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Continue');
  expect(screen.getByRole('button', { name: 'Remove Web' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    true,
  );
  expect(screen.getByRole('alert').textContent).toContain('tool');
  expect(api.send).not.toHaveBeenCalled();
  expect(api.updateConversation).toHaveBeenCalledWith(webConversation.id, {
    providerId: 'openrouter',
    modelId: incompatibleWebModel.id,
    generationSettings: {},
  });
  await u.click(screen.getByRole('button', { name: 'Remove Web' }));
  await waitFor(() =>
    expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
      'disabled',
      false,
    ),
  );
});

test('real web stream status stays with its conversation, streams tokens and shares Stop', async () => {
  const u = await openApp();
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Search current information');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByRole('button', { name: 'Stop', exact: true });
  storedHistory.mockImplementation(async (id) =>
    id === webConversation.id
      ? [
          {
            ...webMessage,
            id: 'streaming-answer',
            content: '',
            status: 'partial',
            web: null,
          },
        ]
      : [],
  );
  expect(screen.queryByText('Searching the web…')).toBeNull();
  await emitStream({ webStatus: 'searching' });
  await screen.findByText('Searching the web…');
  await u.click(screen.getByRole('button', { name: 'Ordinary chat', exact: true }));
  expect(screen.queryByText('Searching the web…')).toBeNull();
  await emitStream({ webStatus: 'reading', delta: 'Current answer' });
  await u.click(screen.getByRole('button', { name: 'Web research', exact: true }));
  await screen.findByText('Reading sources…');
  await screen.findByText('Current answer');
  await u.click(screen.getByRole('button', { name: 'Stop', exact: true }));
  expect(api.stop).toHaveBeenCalledWith(webConversation.id, expect.any(String));
  vi.mocked(api.generationResult).mockResolvedValue({
    conversation: webConversation,
    message: { ...webMessage, id: 'streaming-answer' },
  });
  await emitStream({ done: true });
  await waitFor(() => expect(screen.queryByText('Reading sources…')).toBeNull());
  expect(screen.queryByRole('button', { name: 'Stop', exact: true })).toBeNull();
});

test('a PDF and Auto are submitted together without changing the web setting', async () => {
  const u = await openApp();
  const attachment = {
    id: 'pdf',
    originalName: 'paper.pdf',
    mimeType: 'application/pdf',
    kind: 'pdf' as const,
    sizeBytes: 8,
    sha256: 'hash',
    createdAt: '2026-10-04',
  };
  vi.mocked(api.ingestAttachment).mockResolvedValue(attachment);
  await u.upload(
    screen.getByLabelText('Choose attachments'),
    new File(['%PDF-1.7'], 'paper.pdf', { type: 'application/pdf' }),
  );
  await u.type(
    screen.getByRole('textbox', { name: 'Message' }),
    'Compare with the latest version online',
  );
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() =>
    expect(api.send).toHaveBeenCalledWith(
      webConversation.id,
      'Compare with the latest version online',
      false,
      ['pdf'],
      [],
      undefined,
      expect.any(String),
    ),
  );
  expect(screen.getByRole('button', { name: 'Remove Web' })).toBeTruthy();
  expect(api.updateConversation).not.toHaveBeenCalled();
});

test('startup shell and local chat are usable while provider refresh remains unresolved', async () => {
  let finish!: (models: (typeof webModel)[]) => void;
  vi.mocked(api.refreshModels).mockReturnValue(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  render(App);
  await screen.findByRole('button', { name: 'Remove Web' });
  expect(screen.queryByText('Opening ChatWright…')).toBeNull();
  await userEvent.setup().type(screen.getByRole('textbox', { name: 'Message' }), 'Local draft');
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    false,
  );
  finish([webModel]);
});
test('failed background catalogue refresh leaves cached route usable', async () => {
  vi.mocked(api.refreshModels).mockRejectedValue(new Error('Catalogue offline'));
  render(App);
  await screen.findByRole('button', { name: 'Remove Web' });
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Explore models', exact: true }));
  await screen.findByText(/catalogue refresh failed:.*Catalogue offline/);
  await user.click(screen.getByRole('button', { name: 'Close', exact: true }));
  await userEvent.setup().type(screen.getByRole('textbox', { name: 'Message' }), 'Still usable');
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    false,
  );
});
test('a failed latest-window load reports its error without an unhandled rejection', async () => {
  vi.mocked(api.messagePage)
    .mockResolvedValueOnce({ ...historyPage([webMessage]), hasMoreAfter: true })
    .mockRejectedValueOnce(new Error('History read failed'));
  const u = await openApp();
  await u.click(await screen.findByRole('button', { name: 'Jump to latest' }));
  await waitFor(() =>
    expect(document.querySelector('.toast-error')?.textContent).toContain('History read failed'),
  );
  expect(api.messagePage).toHaveBeenLastCalledWith(webConversation.id, { limit: 120 });
});

test('completion reads one authoritative turn, keeps next draft and never reloads history', async () => {
  const u = await openApp();
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'First');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByRole('button', { name: 'Stop', exact: true });
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Next thought');
  vi.mocked(api.generationResult).mockResolvedValue({
    conversation: { ...webConversation, title: 'Updated title' },
    message: { ...webMessage, id: 'streaming-answer', content: '```python\nprint(42)\n```' },
  });
  const loads = vi.mocked(api.messagePage).mock.calls.length;
  await emitStream({ done: true });
  expect(api.generationResult).toHaveBeenCalledWith(webConversation.id, 'streaming-answer');
  expect(api.messagePage).toHaveBeenCalledTimes(loads);
  expect(screen.getByRole('textbox', { name: 'Message' })).toHaveProperty('value', 'Next thought');
  await waitFor(() => expect(document.querySelector('.hljs-built_in')).toBeTruthy());
  expect(document.querySelector('.chat-heading')?.textContent).toContain('Updated title');
});
test.each(['resolve', 'reject'] as const)(
  'successful completion releases Send before deferred Usage can %s',
  async (outcome) => {
    const u = await openApp();
    await u.type(screen.getByRole('textbox', { name: 'Message' }), 'First');
    await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
    await screen.findByRole('button', { name: 'Stop', exact: true });
    await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Next draft');
    let resolve!: (value: typeof webUsage) => void;
    let reject!: (error: Error) => void;
    let usageSettled = false;
    const pending = new Promise<typeof webUsage>((yes, no) => {
      resolve = yes;
      reject = no;
    });
    vi.mocked(api.usage)
      .mockClear()
      .mockImplementation(() => pending);
    vi.mocked(api.generationResult).mockResolvedValue({
      conversation: { ...webConversation, title: 'Saved authoritative title' },
      message: { ...webMessage, id: 'streaming-answer', content: 'Saved authoritative answer.' },
    });
    const completion = emitStream({ done: true });
    try {
      await screen.findByText('Saved authoritative answer.');
      await waitFor(() =>
        expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
          'disabled',
          false,
        ),
      );
      expect(usageSettled).toBe(false);
      expect(document.querySelector('.generation-status')).toBeNull();
      expect(document.querySelector('.chat-heading')?.textContent).toContain(
        'Saved authoritative title',
      );
      expect(document.querySelector('.message.assistant .message-foot')?.textContent).not.toContain(
        'reported',
      );
      await u.click(screen.getByRole('button', { name: 'Request details' }));
      expect(document.querySelector('.request-details')?.textContent).toContain('reported');
      expect(screen.getByRole('textbox', { name: 'Message' })).toHaveProperty(
        'value',
        'Next draft',
      );
      await waitFor(() => expect(api.usage).toHaveBeenCalledWith('month'));
      if (outcome === 'resolve') resolve({ ...webUsage, costUsd: 31, reportedCostUsd: 31 });
      else reject(new Error('Dashboard unavailable'));
      usageSettled = true;
      await completion;
      await waitFor(() => expect(document.querySelector('.toast-error')).toBeNull());
      if (outcome === 'resolve')
        await screen.findByText(/Accounted monthly cost is approaching or above/);
      expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
        'disabled',
        false,
      );
    } finally {
      resolve(webUsage);
    }
  },
);
test('one header exposes model, settings and web; palette and sidebar shortcuts work', async () => {
  const u = await openApp();
  expect(document.querySelectorAll('.chat-header')).toHaveLength(1);
  expect(document.querySelector('.model-bar')).toBeNull();
  expect(document.querySelector('.chat-header')?.textContent).not.toContain('OpenRouter');
  expect(screen.queryByRole('button', { name: 'Model settings' })).toBeNull();
  await u.click(screen.getByRole('button', { name: 'Choose model: Web model' }));
  await u.click(screen.getByRole('button', { name: 'Model settings' }));
  expect(screen.getByRole('dialog', { name: 'Conversation model settings' })).toBeTruthy();
  await u.keyboard('{Escape}');
  await u.keyboard('{Control>}b{/Control}');
  expect(document.querySelector('.app-shell')?.classList.contains('sidebar-collapsed')).toBe(true);
  await u.keyboard('{Control>}k{/Control}');
  expect(screen.getByRole('dialog', { name: 'Commands' })).toBeTruthy();
  await u.type(screen.getByRole('combobox', { name: 'Search commands' }), 'Focus composer{Enter}');
  await waitFor(() =>
    expect(document.activeElement).toBe(screen.getByRole('textbox', { name: 'Message' })),
  );
});

test('drafts remain conversation-specific when switching during generation', async () => {
  const u = await openApp();
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'First');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByRole('button', { name: 'Stop', exact: true });
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Draft in generating chat');
  await u.click(screen.getByRole('button', { name: 'Ordinary chat', exact: true }));
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Other draft');
  await u.click(screen.getByRole('button', { name: 'Web research', exact: true }));
  expect(screen.getByRole('textbox', { name: 'Message' })).toHaveProperty(
    'value',
    'Draft in generating chat',
  );
  await u.click(screen.getByRole('button', { name: 'Ordinary chat', exact: true }));
  expect(screen.getByRole('textbox', { name: 'Message' })).toHaveProperty('value', 'Other draft');
});
test('an earlier load cannot replace a later visit to the same conversation', async () => {
  let finish!: (messages: Message[]) => void;
  storedHistory
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    )
    .mockResolvedValue([]);
  const u = await openApp();
  expect(screen.getByRole('status').textContent).toContain('Loading conversation');
  await u.click(screen.getByRole('button', { name: 'Ordinary chat', exact: true }));
  storedHistory.mockResolvedValue([{ ...webMessage, id: 'latest', content: 'Latest visit' }]);
  await u.click(screen.getByRole('button', { name: 'Web research', exact: true }));
  await screen.findByText('Latest visit');
  finish([{ ...webMessage, id: 'stale', content: 'Stale visit' }]);
  await waitFor(() => expect(screen.queryByText('Stale visit')).toBeNull());
  expect(screen.getByText('Latest visit')).toBeTruthy();
});

test('attachment ingestion failures remain attached to the initiating conversation', async () => {
  let reject!: (reason: Error) => void;
  vi.mocked(api.ingestAttachment).mockImplementationOnce(
    () =>
      new Promise((_resolve, fail) => {
        reject = fail;
      }),
  );
  const u = await openApp();
  await u.upload(
    screen.getByLabelText('Choose attachments'),
    new File(['notes'], 'notes.md', { type: 'text/markdown' }),
  );
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() => expect(api.ingestAttachment).toHaveBeenCalledOnce());
  await u.click(screen.getByRole('button', { name: 'Ordinary chat', exact: true }));
  reject(new Error('Attachment could not be read'));
  await waitFor(() => expect(screen.queryByText('Attachment could not be read')).toBeNull());
  await u.click(screen.getByRole('button', { name: 'Web research', exact: true }));
  expect(await screen.findByText('Attachment could not be read')).toBeTruthy();
  expect(screen.getByText('notes.md')).toBeTruthy();
  expect(api.send).not.toHaveBeenCalled();
});

async function selectMode(u: ReturnType<typeof userEvent.setup>, name: 'Study' | 'Visual') {
  await u.click(screen.getByRole('button', { name: 'Add files or choose a mode' }));
  await u.click(screen.getByRole('menuitemcheckbox', { name: new RegExp(`^${name}`) }));
}
test('turn modes survive a failed preflight and are consumed only once native send accepts the turn', async () => {
  const u = await openApp();
  await selectMode(u, 'Study');
  await selectMode(u, 'Visual');
  vi.mocked(api.send).mockRejectedValueOnce(new Error('Preflight refused input'));
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Teach ownership');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByText('Preflight refused input');
  expect(screen.getByRole('button', { name: 'Remove Study mode' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Remove Visual mode' })).toBeTruthy();
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() =>
    expect(screen.queryByRole('button', { name: 'Remove Study mode' })).toBeNull(),
  );
  expect(screen.queryByRole('button', { name: 'Remove Visual mode' })).toBeNull();
  expect(api.send).toHaveBeenLastCalledWith(
    webConversation.id,
    'Teach ownership',
    false,
    [],
    ['study', 'visual'],
    undefined,
    expect.any(String),
  );
  expect(screen.getByRole('button', { name: 'Remove Web' })).toBeTruthy();
});
test('attachment ingestion failure preserves selected request modes', async () => {
  const u = await openApp();
  await selectMode(u, 'Study');
  vi.mocked(api.ingestAttachment).mockRejectedValueOnce(new Error('Upload failed'));
  await u.upload(
    screen.getByLabelText('Choose attachments'),
    new File(['source'], 'note.txt', { type: 'text/plain' }),
  );
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByText('Upload failed');
  expect(screen.getByRole('button', { name: 'Remove Study mode' })).toBeTruthy();
  expect(api.send).not.toHaveBeenCalled();
});
test('accepted pending turn consumes its modes even when subsequent provider setup fails', async () => {
  const u = await openApp();
  await u.click(screen.getByRole('button', { name: /New chat/ }));
  await selectMode(u, 'Study');
  const created = { ...offConversation, id: 'created-study', title: 'Study' };
  vi.mocked(api.startChat).mockResolvedValue({
    conversation: created,
    user: { ...userMessage(created.id), requestModes: ['study'] },
  });
  vi.mocked(api.send).mockRejectedValueOnce(new Error('Provider unavailable'));
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Explain');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByText('Provider unavailable');
  expect(screen.queryByRole('button', { name: 'Remove Study mode' })).toBeNull();
  expect(api.startChat).toHaveBeenCalledWith(expect.anything(), 'Explain', [], ['study']);
});
test('activity answers use the ordinary visible send pipeline with Study only and preserve the composer draft', async () => {
  storedHistory.mockResolvedValue([
    {
      ...webMessage,
      id: 'learning-message',
      conversationId: webConversation.id,
      content: 'Try this checkpoint.',
      surfaces: [
        {
          id: 'learning-surface',
          messageId: 'learning-message',
          sequence: 0,
          createdAt: '2026-11-02',
          kind: 'learning_activity',
          payload: {
            kind: 'checkpoint',
            title: 'Ownership',
            prompt: 'Who owns the value?',
            answerType: 'short_text',
            hints: ['Follow the move.'],
          },
        },
      ],
    },
  ]);
  const u = await openApp();
  await selectMode(u, 'Visual');
  await u.type(
    screen.getByRole('textbox', { name: 'Message', exact: true }),
    'Keep this unsent draft',
  );
  await u.type(screen.getByRole('textbox', { name: 'Your answer' }), 'process');
  await u.click(screen.getByRole('button', { name: 'Submit answer' }));
  await waitFor(() =>
    expect(api.send).toHaveBeenCalledWith(
      webConversation.id,
      'Answer to “Ownership”:\n\nprocess',
      false,
      [],
      ['study'],
      'learning-surface',
      expect.any(String),
    ),
  );
  expect(screen.getByRole('textbox', { name: 'Message', exact: true })).toHaveProperty(
    'value',
    'Keep this unsent draft',
  );
  expect(screen.getByRole('button', { name: 'Remove Visual mode' })).toBeTruthy();
  expect(api.updateConversation).not.toHaveBeenCalled();
  expect(screen.getByRole('button', { name: 'Answer sent' })).toHaveProperty('disabled', true);
});
