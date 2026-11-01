import { historyPage } from './history-fixture';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import App from '../src/App.svelte';
import AttachmentPicker from '../src/components/AttachmentPicker.svelte';
import ChatMessage from '../src/components/ChatMessage.svelte';
import ModelPicker from '../src/components/ModelPicker.svelte';
import { api } from '../src/lib/api';
import { selectAttachments, attachmentLimits } from '../src/lib/attachments';
import type { Attachment, Conversation, Message, Model, UsageSummary } from '../src/lib/types';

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
      'updateConversation',
      'ingestAttachment',
      'discardAttachments',
      'attachmentImage',
      'branch',
    ].map((name) => [name, vi.fn()]),
  ),
  errorText: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));

const source: Conversation = {
  id: 'source',
  title: 'Source',
  assistantId: 'tutor',
  folderId: 'study',
  pinned: true,
  archived: false,
  providerId: 'openrouter',
  modelId: 'vision',
  generationSettings: { temperature: 0.4 },
  createdAt: '2026-10-01',
  updatedAt: '2026-10-01',
};
const other: Conversation = {
  ...source,
  id: 'other',
  title: 'Other',
  pinned: false,
  updatedAt: '2026-09-01',
};
const vision: Model = {
  providerId: 'openrouter',
  id: 'vision',
  name: 'Vision model',
  contextLength: 128000,
  promptPrice: null,
  completionPrice: null,
  supportedParameters: ['temperature'],
  reasoning: null,
  responsesCompatible: null,
  fetchedAt: '2026-10-01',
  metadata: { inputModalities: ['text', 'image', 'file'] },
};
const textOnly: Model = {
  ...vision,
  id: 'text-only',
  name: 'Text model',
  metadata: { inputModalities: ['text'] },
};
const unknown: Model = {
  ...vision,
  providerId: 'openai',
  id: 'unknown',
  name: 'Unknown model',
  metadata: {},
};
const attachment: Attachment = {
  id: 'attachment-1',
  originalName: 'notes.txt',
  mimeType: 'text/plain',
  kind: 'text',
  sizeBytes: 13,
  sha256: 'hash',
  createdAt: '2026-10-01',
};
const message = (id: string, role: 'user' | 'assistant' = 'user', content = id): Message => ({
  id,
  conversationId: source.id,
  role,
  content,
  status: 'complete',
  createdAt: '2026-10-01',
  providerId: role === 'assistant' ? source.providerId : null,
  modelId: role === 'assistant' ? source.modelId : null,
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
  requestId: null,
  error: null,
  attachments: [],
});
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
const fileInput = () => screen.getByLabelText('Choose attachments') as HTMLInputElement;
const user = () => userEvent.setup({ applyAccept: false });

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(api.refreshModels).mockImplementation(() => api.models());
  localStorage.clear();
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(private callback: IntersectionObserverCallback) {}
      observe(target: Element) {
        this.callback(
          [{ isIntersecting: true, target } as IntersectionObserverEntry],
          this as unknown as IntersectionObserver,
        );
      }
      disconnect() {}
      unobserve() {}
    },
  );
  URL.createObjectURL = vi.fn(() => 'blob:local-image');
  URL.revokeObjectURL = vi.fn();
  vi.mocked(api.settings).mockResolvedValue({
    personalInstructions: '',
    monthlyBudget: null,
    hasOpenrouterKey: true,
    hasOpenaiKey: true,
  });
  vi.mocked(api.assistants).mockResolvedValue([
    {
      id: 'tutor',
      name: 'Tutor',
      description: '',
      avatar: '',
      instructions: 'Give hints',
      providerId: 'openrouter',
      modelId: 'vision',
      generationSettings: {},
      createdAt: '',
      updatedAt: '',
    },
  ]);
  vi.mocked(api.conversations).mockResolvedValue([source, other]);
  vi.mocked(api.folders).mockResolvedValue([{ id: 'study', name: 'Study', createdAt: '' }]);
  vi.mocked(api.models).mockResolvedValue([vision, textOnly, unknown]);
  vi.mocked(api.quickChatRoute).mockResolvedValue(['openrouter', 'vision']);
  vi.mocked(api.usage).mockResolvedValue(usage);
  storedHistory.mockResolvedValue([]);
  vi.mocked(api.messagePage).mockImplementation(async (id, input) =>
    historyPage(await storedHistory(id), input),
  );
  vi.mocked(api.ingestAttachment).mockImplementation(async (file) => ({
    ...attachment,
    originalName: file.name,
    kind: file.type.startsWith('image/')
      ? 'image'
      : file.type === 'application/pdf'
        ? 'pdf'
        : 'text',
    mimeType: file.type,
  }));
  vi.mocked(api.discardAttachments).mockResolvedValue();
  vi.mocked(api.attachmentImage).mockResolvedValue('data:image/png;base64,preview');
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test('attachment button initiates the file picker; TXT, PDF and image previews appear and remove before send', async () => {
  const u = user();
  let files = [];
  const onChange = vi.fn();
  const view = render(AttachmentPicker, { onChange, onError: vi.fn() });
  const click = vi.spyOn(fileInput(), 'click');
  await u.click(screen.getByRole('button', { name: 'Attach files' }));
  expect(click).toHaveBeenCalledOnce();
  await u.upload(fileInput(), [
    new File(['Exact'], 'notes.txt', { type: 'text/plain' }),
    new File(['%PDF-1.7'], 'paper.pdf', { type: 'application/pdf' }),
    new File(['png'], 'photo.png', { type: 'image/png' }),
  ]);
  files = onChange.mock.calls[0][0];
  await view.rerender({ attachments: files });
  expect(screen.getByText('notes.txt')).toBeTruthy();
  expect(screen.getByText('paper.pdf')).toBeTruthy();
  expect(screen.getByRole('img', { name: 'photo.png' }).getAttribute('src')).toBe(
    'blob:local-image',
  );
  await u.click(screen.getByRole('button', { name: 'Remove paper.pdf' }));
  expect(onChange.mock.calls[1][0].map((a: { file: File }) => a.file.name)).toEqual([
    'notes.txt',
    'photo.png',
  ]);
  expect(api.ingestAttachment).not.toHaveBeenCalled();
});

test.each(['office.docx', 'archive.zip', 'audio.mp3'])(
  'unsupported %s causes a clear selection error',
  async (name) => {
    const onError = vi.fn(),
      onChange = vi.fn();
    render(AttachmentPicker, { onChange, onError });
    await user().upload(fileInput(), new File(['x'], name));
    expect(onError).toHaveBeenCalledWith(expect.stringContaining('unsupported'));
    expect(onChange).not.toHaveBeenCalled();
  },
);

test('count, individual, combined and text-size limits are central and reject the whole selection', () => {
  const sized = (name: string, size: number) => {
    const f = new File(['x'], name);
    Object.defineProperty(f, 'size', { value: size });
    return f;
  };
  expect(() =>
    selectAttachments(
      [],
      Array.from({ length: 9 }, () => sized('a.txt', 1)),
    ),
  ).toThrow('maximum 8');
  expect(() =>
    selectAttachments([], [sized('huge.pdf', attachmentLimits.maxFileBytes + 1)]),
  ).toThrow('10 MiB');
  expect(() =>
    selectAttachments([], [sized('large.txt', attachmentLimits.maxTextBytes + 1)]),
  ).toThrow('256 KiB');
  expect(() =>
    selectAttachments(
      [],
      Array.from({ length: 3 }, () => sized('paper.pdf', 8 * 1024 * 1024)),
    ),
  ).toThrow('combined');
  expect(() =>
    selectAttachments([], [new File(['png'], 'fake.png', { type: 'application/pdf' })]),
  ).toThrow('unsupported');
});

test('draft attachments survive navigation independently; selecting in New chat remains lazy', async () => {
  const u = user();
  render(App);
  await screen.findByRole('main');
  await u.upload(fileInput(), new File(['source'], 'source.txt', { type: 'text/plain' }));
  await u.click(screen.getByRole('button', { name: 'Other', exact: true }));
  expect(screen.queryByText('source.txt')).toBeNull();
  await u.upload(fileInput(), new File(['other'], 'other.md', { type: 'text/markdown' }));
  await u.click(screen.getByRole('button', { name: /^Source/ }));
  expect(screen.getByText('source.txt')).toBeTruthy();
  expect(screen.queryByText('other.md')).toBeNull();
  await u.click(screen.getByRole('button', { name: 'Remove source.txt' }));
  await u.click(screen.getByRole('button', { name: 'Other', exact: true }));
  expect(screen.getByText('other.md')).toBeTruthy();
  await u.click(screen.getByRole('button', { name: /New chat/ }));
  await u.upload(fileInput(), new File(['new'], 'pending.txt', { type: 'text/plain' }));
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.ingestAttachment).not.toHaveBeenCalled();
});

test('an attachment-only first send commits IDs and renders the sent file without dumping its contents', async () => {
  const u = user();
  const saved = { ...source, id: 'new', title: 'Attached files', assistantId: null };
  const sent = { ...message('sent', 'user', ''), conversationId: 'new', attachments: [attachment] };
  vi.mocked(api.startChat).mockImplementation(async () => {
    vi.mocked(api.conversations).mockResolvedValue([saved, source, other]);
    return { conversation: saved, user: sent };
  });
  vi.mocked(api.send).mockResolvedValue({
    user: null,
    assistant: { ...message('partial', 'assistant', ''), conversationId: 'new', status: 'partial' },
  });
  render(App);
  await screen.findByRole('main');
  await u.click(screen.getByRole('button', { name: /New chat/ }));
  const file = new File(['hidden data'], 'notes.txt', { type: 'text/plain' });
  await u.upload(fileInput(), file);
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() =>
    expect(api.startChat).toHaveBeenCalledWith(
      expect.objectContaining({ providerId: 'openrouter' }),
      '',
      [attachment.id],
    ),
  );
  expect(api.ingestAttachment).toHaveBeenCalledWith(file);
  expect(api.send).toHaveBeenCalledWith('new', '', true, []);
  expect(await screen.findByLabelText('Message attachments')).toHaveProperty(
    'textContent',
    expect.stringContaining('notes.txt'),
  );
  expect(screen.queryByText('hidden data')).toBeNull();
  expect(screen.queryByLabelText('Draft attachments')).toBeNull();
});

test('existing conversation send passes ingested IDs; preflight failure discards staging and preserves draft', async () => {
  const u = user();
  vi.mocked(api.send).mockRejectedValue(new Error('Context limit exceeded'));
  render(App);
  await screen.findByRole('main');
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Question');
  await u.upload(fileInput(), new File(['exact'], 'notes.txt', { type: 'text/plain' }));
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() => expect(api.discardAttachments).toHaveBeenCalledWith([attachment.id]));
  expect(api.send).toHaveBeenCalledWith(source.id, 'Question', false, [attachment.id]);
  expect(screen.getByRole('textbox', { name: 'Message' })).toHaveProperty('value', 'Question');
  expect(screen.getByText('notes.txt')).toBeTruthy();
});

test('unreadable attachment fails before conversation persistence and retains the selected draft', async () => {
  const u = user();
  vi.mocked(api.ingestAttachment).mockRejectedValue(new Error('Could not read notes.txt'));
  render(App);
  await screen.findByRole('main');
  await u.click(screen.getByRole('button', { name: /New chat/ }));
  await u.upload(fileInput(), new File(['exact'], 'notes.txt', { type: 'text/plain' }));
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  expect(await screen.findByRole('alert')).toHaveProperty(
    'textContent',
    expect.stringContaining('Could not read'),
  );
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.send).not.toHaveBeenCalled();
  expect(screen.getByText('notes.txt')).toBeTruthy();
});

test('navigation during failed ingestion keeps the attachment in its original draft', async () => {
  const u = user();
  let fail!: (error: Error) => void;
  vi.mocked(api.ingestAttachment).mockImplementation(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  render(App);
  await screen.findByRole('main');
  await u.upload(fileInput(), new File(['exact'], 'notes.txt', { type: 'text/plain' }));
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await u.click(screen.getByRole('button', { name: 'Other', exact: true }));
  fail(new Error('Read failed'));
  expect(screen.queryByText('Read failed')).toBeNull();
  expect(screen.queryByText('notes.txt')).toBeNull();
  await u.click(screen.getByRole('button', { name: 'Source', exact: true }));
  expect(await screen.findByText('Read failed')).toBeTruthy();
  expect(screen.getByText('notes.txt')).toBeTruthy();
  expect(api.send).not.toHaveBeenCalled();
});

test('discarding an unsaved chat during ingestion cannot persist it afterwards', async () => {
  const u = user();
  let finish!: (value: Attachment) => void;
  vi.mocked(api.ingestAttachment).mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  render(App);
  await screen.findByRole('main');
  await u.click(screen.getByRole('button', { name: /New chat/ }));
  await u.upload(fileInput(), new File(['exact'], 'notes.txt', { type: 'text/plain' }));
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await u.click(screen.getByRole('button', { name: 'Conversation actions' }));
  await u.click(screen.getByRole('menuitem', { name: 'Discard unsaved chat' }));
  await u.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Discard chat' }));
  finish(attachment);
  await waitFor(() => expect(api.discardAttachments).toHaveBeenCalledWith([attachment.id]));
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.send).not.toHaveBeenCalled();
});

test('image draft and historical image compatibility block sending and are discoverable in the picker', async () => {
  const u = user();
  vi.mocked(api.conversations).mockResolvedValue([{ ...source, modelId: textOnly.id }]);
  render(App);
  await screen.findByRole('main');
  await u.upload(fileInput(), new File(['png'], 'photo.png', { type: 'image/png' }));
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    true,
  );
  expect(screen.getByRole('alert')).toHaveProperty(
    'textContent',
    expect.stringContaining('unsupported'),
  );
  expect(api.ingestAttachment).not.toHaveBeenCalled();
  await u.click(screen.getByRole('button', { name: /Choose model: Text model/ }));
  expect(
    screen.getAllByText('Incompatible with this conversation’s attachments').length,
  ).toBeGreaterThan(0);
});

test('historical input blocks a text-only route even with an ordinary text draft', async () => {
  const u = user();
  vi.mocked(api.conversations).mockResolvedValue([{ ...source, modelId: textOnly.id }]);
  storedHistory.mockResolvedValue([
    {
      ...message('image'),
      attachments: [{ ...attachment, kind: 'image', originalName: 'earlier.png' }],
    },
    message('answer', 'assistant'),
  ]);
  render(App);
  await screen.findByRole('main');
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Continue');
  expect(screen.getByRole('alert')).toHaveProperty(
    'textContent',
    expect.stringContaining('earlier.png'),
  );
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    true,
  );
  expect(api.send).not.toHaveBeenCalled();
});

test('unverified image capability stays selectable and is marked incompatible', async () => {
  render(ModelPicker, {
    models: [vision, unknown],
    modelId: vision.id,
    providerId: 'openrouter',
    requiredInput: [{ kind: 'image', originalName: 'photo.png' }],
    onSelect: vi.fn(),
  });
  const u = user();
  await u.click(screen.getByRole('button', { name: /Vision model/ }));
  await u.type(screen.getByRole('textbox', { name: 'Search models' }), 'Unknown model');
  await u.hover(screen.getByRole('button', { name: /Unknown model/ }));
  await u.click(screen.getByText(/Model details · Unknown model/));
  expect(screen.getByText(/Rich input capabilities unverified/)).toBeTruthy();
  expect(screen.getByText('Incompatible with this conversation’s attachments')).toBeTruthy();
  expect(screen.getByRole('button', { name: /Unknown model/ })).toHaveProperty('disabled', false);
});

test.each([
  ['C', 'user'],
  ['B', 'assistant'],
] as const)('branching from persisted %s opens an independent copied prefix', async (point) => {
  const u = user();
  const history = [
    message('A'),
    message('B', 'assistant'),
    message('C'),
    message('D', 'assistant'),
  ];
  const branch = {
    ...source,
    id: 'branch',
    title: 'Source (branch)',
    pinned: false,
    archived: false,
    branchedFromConversationId: source.id,
    branchedFromMessageId: point,
  };
  const prefix = history
    .slice(0, point === 'C' ? 3 : 2)
    .map((m) => ({ ...m, id: `copy-${m.id}`, conversationId: branch.id, historyCopy: true }));
  storedHistory.mockImplementation(async (id) => (id === branch.id ? prefix : history));
  vi.mocked(api.branch).mockImplementation(async () => {
    vi.mocked(api.conversations).mockResolvedValue([branch, source, other]);
    return branch;
  });
  render(App);
  await screen.findByRole('main');
  const bubble = screen.getByText(point, { selector: '.markdown p' }).closest('article')!;
  await u.click(within(bubble).getByRole('button', { name: 'Branch from here' }));
  await waitFor(() =>
    expect(
      screen.getByRole('button', { name: /^Source \(branch\)/ }).getAttribute('aria-current'),
    ).toBe('page'),
  );
  expect(api.branch).toHaveBeenCalledWith(source.id, point);
  expect(screen.queryByText('D', { selector: '.markdown p' })).toBeNull();
  expect(screen.queryByText('Copied history')).toBeNull();
  expect(document.querySelectorAll('.branch-provenance')).toHaveLength(1);
  expect(document.querySelector('.branch-provenance')?.textContent).toContain('Source');
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.send).not.toHaveBeenCalled();
});

test('branch actions exclude transient partial output and disable stable messages throughout generation', async () => {
  const u = user();
  const stable = message('stable');
  const partial = { ...message('partial', 'assistant'), status: 'partial' as const };
  storedHistory.mockResolvedValue([stable, partial]);
  vi.mocked(api.send).mockResolvedValue({
    user: message('new'),
    assistant: { ...partial, id: 'new-partial' },
  });
  render(App);
  await screen.findByRole('main');
  expect(screen.getAllByRole('button', { name: 'Branch from here' })).toHaveLength(1);
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Continue');
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await screen.findByRole('button', { name: 'Stop', exact: true });
  for (const button of screen.getAllByRole('button', { name: 'Branch from here' }))
    expect(button).toHaveProperty('disabled', true);
  expect(api.branch).not.toHaveBeenCalled();
});

test('regeneration retries a copied user prefix with persisted attachments and preserves the original chat and its draft', async () => {
  const u = user();
  const prompt = { ...message('prompt'), attachments: [attachment] };
  const failedAnswer = { ...message('failed answer', 'assistant'), status: 'failed' as const };
  const answer = message('original answer', 'assistant');
  const branch = { ...source, id: 'regenerated', title: 'Source (branch)', pinned: false };
  const copiedPrompt = {
    ...prompt,
    id: 'copied-prompt',
    conversationId: branch.id,
    historyCopy: true,
  };
  storedHistory.mockImplementation(async (id) =>
    id === source.id ? [prompt, failedAnswer, answer] : [copiedPrompt],
  );
  vi.mocked(api.branch).mockImplementation(async () => {
    vi.mocked(api.conversations).mockResolvedValue([branch, source, other]);
    return branch;
  });
  vi.mocked(api.send).mockResolvedValue({
    user: null,
    assistant: {
      ...answer,
      id: 'new-answer',
      conversationId: branch.id,
      status: 'partial',
      content: '',
    },
  });
  render(App);
  await screen.findByRole('main');
  await screen.findByText('original answer', { selector: '.markdown p' });
  await u.type(screen.getByRole('textbox', { name: 'Message' }), 'Unsent follow-up');
  await u.click(screen.getByRole('button', { name: 'Regenerate response' }));
  await waitFor(() => expect(api.send).toHaveBeenCalledExactlyOnceWith(branch.id, '', true, []));
  expect(api.branch).toHaveBeenCalledExactlyOnceWith(source.id, prompt.id);
  expect(api.startChat).not.toHaveBeenCalled();
  expect(api.ingestAttachment).not.toHaveBeenCalled();
  expect(screen.queryByText('original answer', { selector: '.markdown p' })).toBeNull();
  expect(screen.getByText('notes.txt')).toBeTruthy();
  await u.click(screen.getByRole('button', { name: 'Source', exact: true }));
  expect(await screen.findByText('original answer', { selector: '.markdown p' })).toBeTruthy();
  expect(screen.getByRole('textbox', { name: 'Message' })).toHaveProperty(
    'value',
    'Unsent follow-up',
  );
});

test('sent images load thumbnails and an explicit larger in-app preview', async () => {
  const image = {
    ...attachment,
    kind: 'image' as const,
    mimeType: 'image/png',
    originalName: 'photo.png',
  };
  render(ChatMessage, { message: { ...message('m'), attachments: [image] } });
  await waitFor(() => expect(api.attachmentImage).toHaveBeenCalledWith(image.id));
  expect(await screen.findByRole('img', { name: 'photo.png' })).toBeTruthy();
  await user().click(screen.getByRole('button', { name: 'Preview photo.png' }));
  expect(await screen.findByRole('dialog', { name: 'photo.png' })).toBeTruthy();
  expect(api.attachmentImage).toHaveBeenCalledWith(image.id, false);
});
