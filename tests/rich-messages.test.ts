import { historyPage } from './history-fixture';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import App from '../src/App.svelte';
import AttachmentPicker from '../src/components/AttachmentPicker.svelte';
import ChatMessage from '../src/components/ChatMessage.svelte';
import ModelPicker from '../src/components/ModelPicker.svelte';
import { api } from '../src/lib/api';
import { selectAttachments, attachmentLimits, clipboardImages } from '../src/lib/attachments';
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
      'beginOperation',
      'releaseOperation',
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
  position: 0,
  predecessorId: null,
  provenance: 'local',
  usageLocal: true,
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

test('imported history has no branch banner or local cost claim', async () => {
  const imported: Message = {
    ...message('Imported answer', 'assistant'),
    provenance: 'imported',
    historyCopy: false,
    usageLocal: false,
  };
  storedHistory.mockResolvedValue([message('Imported question'), imported]);
  render(App);
  await screen.findByText('Imported answer', { selector: '.markdown p' });
  expect(document.querySelector('.branch-provenance')).toBeNull();
  await user().click(screen.getByRole('button', { name: 'Request details' }));
  expect(screen.getByText('Imported history; no request usage on this device.')).toBeTruthy();
  expect(screen.queryByText('Cost unknown')).toBeNull();
  expect(screen.queryByText(/Copied history/)).toBeNull();
});

test.each([
  [
    'legacy_unknown',
    false,
    'Historical content; origin unconfirmed. Excluded from local request usage.',
  ],
  ['imported', false, null],
  ['local', true, null],
  ['legacy_unknown', true, null],
] as const)(
  'conversation header handles %s / usageLocal=%s honestly',
  async (provenance, usageLocal, label) => {
    storedHistory.mockResolvedValue([
      {
        ...message('historical'),
        historyCopy: !usageLocal,
        provenance,
        usageLocal,
      },
    ]);
    render(App);
    await screen.findByText('historical');
    const notice = document.querySelector('.branch-provenance');
    expect(notice?.textContent.trim() ?? null).toBe(label);
    expect(screen.queryByText(/Branched from/)).toBeNull();
  },
);

test('confirmed copied history without ancestry does not invent a source relationship', async () => {
  storedHistory.mockResolvedValue([
    {
      ...message('copied'),
      historyCopy: true,
      provenance: 'branch_copy',
      usageLocal: false,
    },
  ]);
  render(App);
  await screen.findByText('copied');
  expect(document.querySelectorAll('.branch-provenance')).toHaveLength(1);
  expect(document.querySelector('.branch-provenance')?.textContent).toContain(
    'Copied branch history; source conversation unavailable.',
  );
  expect(screen.queryByText(/Branched from/)).toBeNull();
});

test.each(['provenance', 'usageLocal'] as const)(
  'missing persisted %s cannot imply a local charge',
  async (field) => {
    const incomplete = {
      ...message('answer', 'assistant'),
      costSource: 'provider-reported',
      reportedCostUsd: 12,
    };
    // Simulate malformed IPC at runtime despite the required TypeScript contract.
    delete (incomplete as Partial<Message>)[field];
    render(ChatMessage, { message: incomplete as Message });
    await fireEvent.click(screen.getByRole('button', { name: 'Request details' }));
    const details = screen.getByRole('region', { name: 'Request details' });
    expect(details.textContent).toContain('Acquisition metadata unavailable');
    expect(details.textContent).not.toContain('reported');
    expect(details.textContent).not.toContain('Cost unknown');
  },
);

test.each([
  ['branch_copy', true, 'Copied history; this branch incurred no request cost.'],
  ['legacy_unknown', false, 'Historical origin unconfirmed; excluded from local request usage.'],
] as const)(
  'request details use explicit %s provenance',
  async (provenance, historyCopy, label) => {
    render(ChatMessage, {
      message: {
        ...message('Saved answer', 'assistant'),
        provenance,
        historyCopy,
        usageLocal: false,
      },
    });
    await user().click(screen.getByRole('button', { name: 'Request details' }));
    expect(screen.getByText(label)).toBeTruthy();
    expect(screen.queryByText('Cost unknown')).toBeNull();
  },
);

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(api.beginOperation).mockImplementation(async () => crypto.randomUUID());
  vi.mocked(api.releaseOperation).mockResolvedValue();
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

test('existing attachment picker opens and preserves TXT, PDF and image previews and removal', async () => {
  const u = user();
  let files = [];
  const onChange = vi.fn();
  const view = render(AttachmentPicker, { onChange, onError: vi.fn() });
  const click = vi.spyOn(fileInput(), 'click');
  view.component.chooseFiles();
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

test.each(['office.docm', 'archive.zip', 'audio.mp3'])(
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
  ).toThrow('2 MiB');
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

test('attachment preparation locks the current route and Stop restores editing without dispatch', async () => {
  const u = user();
  let finish!: (value: Attachment) => void;
  vi.mocked(api.ingestAttachment).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  vi.mocked(api.stop).mockResolvedValue();
  render(App);
  await screen.findByRole('main');
  await u.upload(fileInput(), new File(['notes'], 'notes.txt', { type: 'text/plain' }));
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() => expect(api.ingestAttachment).toHaveBeenCalledOnce());
  expect(screen.getByRole('button', { name: /^Choose model:/ })).toHaveProperty('disabled', true);
  await u.click(screen.getByRole('button', { name: 'Stop', exact: true }));
  finish(attachment);
  await waitFor(() =>
    expect(screen.getByRole('button', { name: /^Choose model:/ })).toHaveProperty(
      'disabled',
      false,
    ),
  );
  expect(api.send).not.toHaveBeenCalled();
  expect(api.startChat).not.toHaveBeenCalled();
  expect(screen.getByText('notes.txt')).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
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
  expect(api.send).toHaveBeenCalledWith('new', '', true, [], [], undefined, expect.any(String));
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
  expect(api.send).toHaveBeenCalledWith(
    source.id,
    'Question',
    false,
    [attachment.id],
    [],
    undefined,
    expect.any(String),
  );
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
    configuredProviders: ['openrouter'],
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
  const prefix = history.slice(0, point === 'C' ? 3 : 2).map((m) => ({
    ...m,
    id: `copy-${m.id}`,
    conversationId: branch.id,
    historyCopy: true,
    provenance: 'branch_copy' as const,
    usageLocal: false,
  }));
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
    provenance: 'branch_copy' as const,
    usageLocal: false,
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
  await waitFor(() =>
    expect(api.send).toHaveBeenCalledExactlyOnceWith(
      branch.id,
      '',
      true,
      [],
      [],
      undefined,
      expect.any(String),
    ),
  );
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

function pasteData(files: File[], path: 'items' | 'files' | 'both' = 'items') {
  return {
    items:
      path === 'files'
        ? []
        : files.map((file) => ({ kind: 'file', type: file.type, getAsFile: () => file })),
    files: path === 'items' ? [] : files,
    getData: () => '',
  };
}
async function pasteImages(files: File[], path: 'items' | 'files' | 'both' = 'items') {
  const event = new Event('paste', { bubbles: true, cancelable: true });
  Object.defineProperty(event, 'clipboardData', { value: pasteData(files, path) });
  await fireEvent(screen.getByRole('textbox', { name: 'Message', exact: true }), event);
  return event;
}

test('text-only clipboard paste preserves native text editing', async () => {
  const u = user();
  render(App);
  const input = await screen.findByRole('textbox', { name: 'Message', exact: true });
  await u.click(input);
  await u.paste('ordinary text\nsecond line');
  expect(input).toHaveProperty('value', 'ordinary text\nsecond line');
  expect(screen.queryByLabelText('Draft attachments')).toBeNull();
});
test.each([
  ['image/png', 'png', 'items'],
  ['image/jpeg', 'jpg', 'items'],
  ['image/webp', 'webp', 'files'],
  ['image/png', 'png', 'both'],
] as const)(
  'paste %s via %s/%s uses one existing preview, retains text and removes normally',
  async (mime, ext, path) => {
    const u = user();
    render(App);
    const input = await screen.findByRole('textbox', { name: 'Message', exact: true });
    await u.type(input, 'Keep this draft');
    const event = await pasteImages([new File(['image'], `image.${ext}`, { type: mime })], path);
    expect(event.defaultPrevented).toBe(true);
    const preview = screen.getByLabelText('Draft attachments');
    expect(preview.querySelectorAll('img')).toHaveLength(1);
    const name = preview.querySelector('strong')!.textContent!;
    expect(name).toMatch(new RegExp(`^Screenshot-[^:]+-1\\.${ext}$`));
    expect(input).toHaveProperty('value', 'Keep this draft');
    await u.click(screen.getByRole('button', { name: `Remove ${name}` }));
    expect(screen.queryByLabelText('Draft attachments')).toBeNull();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:local-image');
  },
);
test('multiple images in one paste have unique names and one draft entry per image', async () => {
  render(App);
  await screen.findByRole('main');
  await pasteImages(
    Array.from({ length: 3 }, () => new File(['png'], 'image.png', { type: 'image/png' })),
    'both',
  );
  const names = [...screen.getByLabelText('Draft attachments').querySelectorAll('strong')].map(
    (el) => el.textContent,
  );
  expect(names).toHaveLength(3);
  expect(new Set(names).size).toBe(3);
});
test('paste selection still rejects attachment count and size limits without losing the typed draft', async () => {
  render(App);
  const input = await screen.findByRole('textbox', { name: 'Message', exact: true });
  await user().type(input, 'Kept');
  await pasteImages(
    Array.from({ length: 9 }, () => new File(['x'], 'image.png', { type: 'image/png' })),
  );
  expect(screen.getByRole('alert').textContent).toContain('maximum 8');
  await pasteImages([
    new File([new Uint8Array(attachmentLimits.maxFileBytes + 1)], 'image.png', {
      type: 'image/png',
    }),
  ]);
  expect(screen.getByRole('alert').textContent).toContain('10 MiB');
  expect(screen.queryByLabelText('Draft attachments')).toBeNull();
  expect(input).toHaveProperty('value', 'Kept');
});
test('pasted image uses normal ingestion/send, reloads persisted, and never repeats ingestion', async () => {
  const u = user();
  const image = {
    ...attachment,
    originalName: 'saved.png',
    mimeType: 'image/png',
    kind: 'image' as const,
  };
  const saved = { ...message('saved', 'user', 'Describe'), attachments: [image] };
  vi.mocked(api.ingestAttachment).mockResolvedValue(image);
  vi.mocked(api.send).mockImplementation(async () => {
    storedHistory.mockResolvedValue([saved]);
    return { user: saved, assistant: { ...message('answer', 'assistant'), status: 'partial' } };
  });
  render(App);
  const input = await screen.findByRole('textbox', { name: 'Message', exact: true });
  await u.type(input, 'Describe');
  await pasteImages([new File(['png'], 'image.png', { type: 'image/png' })]);
  await u.click(screen.getByRole('button', { name: 'Send', exact: true }));
  await waitFor(() =>
    expect(api.send).toHaveBeenCalledWith(
      source.id,
      'Describe',
      false,
      [image.id],
      [],
      undefined,
      expect.any(String),
    ),
  );
  expect(vi.mocked(api.ingestAttachment).mock.calls[0][0]).toHaveProperty('type', 'image/png');
  expect(screen.queryByLabelText('Draft attachments')).toBeNull();
  expect(screen.getByLabelText('Message attachments').textContent).toContain('saved.png');
  await u.click(screen.getByRole('button', { name: 'Other', exact: true }));
  await u.click(screen.getByRole('button', { name: 'Source', exact: true }));
  expect(await screen.findByRole('img', { name: 'saved.png' })).toBeTruthy();
  expect(api.ingestAttachment).toHaveBeenCalledOnce();
});
test('pasting into an incompatible model still attaches and exposes the shared compatibility error before send', async () => {
  vi.mocked(api.conversations).mockResolvedValue([{ ...source, modelId: textOnly.id }]);
  render(App);
  await screen.findByRole('main');
  await pasteImages([new File(['png'], 'image.png', { type: 'image/png' })]);
  expect(screen.getByLabelText('Draft attachments')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Send', exact: true })).toHaveProperty(
    'disabled',
    true,
  );
  expect(screen.getByRole('alert').textContent).toContain('unsupported');
  expect(api.ingestAttachment).not.toHaveBeenCalled();
});

test('historical editor is user-only, exact, single, multiline, validates changes and returns focus on Escape', async () => {
  const u = user();
  const exact = '  Original\nsecond line  ';
  storedHistory.mockResolvedValue([
    message('first', 'user', exact),
    message('answer', 'assistant'),
    message('second'),
  ]);
  render(App);
  const buttons = await screen.findAllByRole('button', { name: 'Edit message', exact: true });
  expect(buttons).toHaveLength(2);
  expect(document.querySelector('.assistant [aria-label="Edit message"]')).toBeNull();
  await u.click(buttons[0]);
  const editor = screen.getByRole('textbox', { name: 'Edit user message' });
  expect(editor).toBe(document.activeElement);
  expect(editor).toHaveProperty('value', exact);
  expect(screen.getByRole('button', { name: 'Send edited prompt' })).toHaveProperty(
    'disabled',
    true,
  );
  await u.clear(editor);
  await u.type(editor, '   ');
  expect(screen.getByRole('button', { name: 'Send edited prompt' })).toHaveProperty(
    'disabled',
    true,
  );
  await u.clear(editor);
  await u.type(editor, 'Changed{Enter}line');
  expect(editor).toHaveProperty('value', 'Changed\nline');
  expect(api.branch).not.toHaveBeenCalled();
  await u.keyboard('{Escape}');
  expect(screen.queryByRole('textbox', { name: 'Edit user message' })).toBeNull();
  expect(document.activeElement).toHaveProperty('title', 'Edit message');
  await u.click(screen.getAllByRole('button', { name: 'Edit message' })[0]);
  await u.click(screen.getByRole('button', { name: 'Edit message' }));
  expect(screen.getAllByRole('textbox', { name: 'Edit user message' })).toHaveLength(1);
  expect(screen.getByRole('textbox', { name: 'Edit user message' })).toHaveProperty(
    'value',
    'second',
  );
});
test('Ctrl+Enter edits through the native branch contract then retries the persisted turn; original history and draft remain', async () => {
  const u = user();
  const history = [
    message('first'),
    message('first-answer', 'assistant'),
    { ...message('edit-me'), attachments: [attachment] },
    message('old-answer', 'assistant'),
  ];
  const branch = {
    ...source,
    id: 'edited',
    title: 'Source (branch)',
    branchedFromConversationId: source.id,
    branchedFromMessageId: 'edit-me',
  };
  const edited = {
    ...history[2],
    id: 'edited-user',
    content: '  New prompt\nexact  ',
    conversationId: branch.id,
  };
  const branchHistory = [
    ...history.slice(0, 2).map((m) => ({
      ...m,
      id: `copy-${m.id}`,
      conversationId: branch.id,
      historyCopy: true,
      provenance: 'branch_copy' as const,
      usageLocal: false,
    })),
    edited,
  ];
  storedHistory.mockImplementation(async (id) => (id === branch.id ? branchHistory : history));
  vi.mocked(api.branch).mockImplementation(async () => {
    vi.mocked(api.conversations).mockResolvedValue([branch, source, other]);
    return branch;
  });
  vi.mocked(api.send).mockRejectedValue(new Error('Provider unavailable'));
  render(App);
  await screen.findByRole('main');
  await u.type(screen.getByRole('textbox', { name: 'Message', exact: true }), 'Unsent draft');
  const bubble = screen.getByText('edit-me', { selector: '.markdown p' }).closest('article')!;
  await u.click(within(bubble).getByRole('button', { name: 'Edit message' }));
  const editor = screen.getByRole('textbox', { name: 'Edit user message' });
  await fireEvent.input(editor, { target: { value: edited.content } });
  await u.keyboard('{Control>}{Enter}{/Control}');
  await waitFor(() =>
    expect(api.send).toHaveBeenCalledWith(
      branch.id,
      '',
      true,
      [],
      [],
      undefined,
      expect.any(String),
    ),
  );
  expect(api.branch).toHaveBeenCalledExactlyOnceWith(source.id, 'edit-me', edited.content);
  expect(api.ingestAttachment).not.toHaveBeenCalled();
  expect(screen.queryByText('old-answer', { selector: '.markdown p' })).toBeNull();
  expect(screen.getByText('notes.txt')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Retry response' })).toBeTruthy();
  expect(document.querySelector('.branch-provenance')?.textContent).toContain('Source');
  expect(screen.getByRole('textbox', { name: 'Message', exact: true })).toBe(
    document.activeElement,
  );
  vi.mocked(api.send).mockResolvedValue({
    user: null,
    assistant: {
      ...message('new-answer', 'assistant'),
      conversationId: branch.id,
      status: 'partial',
    },
  });
  await u.click(screen.getByRole('button', { name: 'Retry response' }));
  await waitFor(() => expect(api.send).toHaveBeenCalledTimes(2));
  await u.click(screen.getByRole('button', { name: 'Source', exact: true }));
  expect(await screen.findByText('old-answer', { selector: '.markdown p' })).toBeTruthy();
  expect(screen.getByRole('textbox', { name: 'Message', exact: true })).toHaveProperty(
    'value',
    'Unsent draft',
  );
  expect(history[2].content).toBe('edit-me');
});
test('branch creation failure retains inline edited text and stays on original conversation', async () => {
  const u = user();
  storedHistory.mockResolvedValue([message('prompt'), message('answer', 'assistant')]);
  vi.mocked(api.branch).mockRejectedValue(new Error('Cannot save branch'));
  render(App);
  await u.click(await screen.findByRole('button', { name: 'Edit message' }));
  const editor = screen.getByRole('textbox', { name: 'Edit user message' });
  await u.clear(editor);
  await u.type(editor, 'Keep unsent edit');
  await u.click(screen.getByRole('button', { name: 'Send edited prompt' }));
  expect(await screen.findByRole('alert')).toHaveProperty('textContent', 'Cannot save branch');
  expect(editor).toHaveProperty('value', 'Keep unsent edit');
  expect(
    screen.getByRole('button', { name: 'Source', exact: true }).getAttribute('aria-current'),
  ).toBe('page');
  expect(api.send).not.toHaveBeenCalled();
});

test('clipboard falls back when image items are unreadable and preserves named files and event MIME', () => {
  const image = new File(['png'], 'diagram.png', { type: 'image/png' });
  const clipboard = {
    files: [image],
    items: [{ kind: 'file', type: 'image/png', getAsFile: () => null }],
  } as unknown as DataTransfer;
  expect(clipboardImages(clipboard)).toEqual([image]);
  expect(clipboardImages(null)).toEqual([]);
});

test('an unnamed clipboard blob uses its item MIME and a valid unique generated extension', () => {
  const clipboard = {
    files: [],
    items: [{ kind: 'file', type: 'image/jpeg', getAsFile: () => new File(['jpeg'], '') }],
  } as unknown as DataTransfer;
  const [file] = clipboardImages(clipboard, new Date('2026-11-01T10:00:00Z'));
  expect(file.name).toBe('Screenshot-2026-11-01T10-00-00-000Z-1.jpg');
  expect(file.type).toBe('image/jpeg');
  expect(selectAttachments([], [file])).toHaveLength(1);
});
