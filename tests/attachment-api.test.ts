import { afterEach, expect, test, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { attachmentLimits } from '../src/lib/attachments';
import type { Attachment } from '../src/lib/types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
afterEach(() => {
  vi.resetAllMocks();
  vi.resetModules();
});
const record: Attachment = {
  id: 'stored',
  originalName: 'file.txt',
  mimeType: 'text/plain',
  kind: 'text',
  sizeBytes: 1,
  sha256: 'hash',
  createdAt: '',
};
function syntheticFile(bytes: Uint8Array) {
  return {
    name: 'file.txt',
    size: bytes.length,
    slice: (start: number, end: number) => ({
      arrayBuffer: async () => bytes.slice(start, end).buffer,
    }),
  } as File;
}

test('pending preparation identity crosses start_chat IPC separately from persisted conversation input', async () => {
  const { api } = await import('../src/lib/api');
  const input = {
    assistantId: null,
    folderId: null,
    providerId: 'openai' as const,
    modelId: 'fixture',
    generationSettings: {},
    webMode: 'off' as const,
  };
  await api.startChat(
    { ...input, preparationId: 'pending:frontend-identity', operationId: 'operation' },
    'question',
  );
  expect(invoke).toHaveBeenCalledExactlyOnceWith('start_chat', {
    preparationId: 'pending:frontend-identity',
    operationId: 'operation',
    input,
    content: 'question',
  });
});

test.each([false, true])(
  'ingestion uses bounded %s Android/base64 or desktop/raw IPC and exact bytes',
  async (android) => {
    const bytes = new Uint8Array(attachmentLimits.chunkBytes + 3);
    bytes.fill(65);
    bytes[bytes.length - 1] = 255;
    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === 'attachment_platform') return android;
      if (command === 'begin_attachment') return 'upload-id';
      if (command === 'finish_attachment') return record;
      return undefined;
    });
    const { api } = await import('../src/lib/api');
    expect(await api.ingestAttachment(syntheticFile(bytes))).toEqual(record);
    const command = android ? 'append_attachment_base64' : 'append_attachment';
    const uploads = vi.mocked(invoke).mock.calls.filter(([name]) => name === command);
    expect(uploads).toHaveLength(2);
    const received = uploads.flatMap(([, data, options]) => {
      if (android) {
        const chunk = data as { id: string; data: string };
        expect(chunk.id).toBe('upload-id');
        expect(chunk.data.length).toBeLessThanOrEqual(
          Math.ceil(attachmentLimits.chunkBytes / 3) * 4,
        );
        return Array.from(atob(chunk.data), (c) => c.charCodeAt(0));
      }
      expect(options).toEqual({ headers: { 'x-attachment-id': 'upload-id' } });
      expect((data as ArrayBuffer).byteLength).toBeLessThanOrEqual(attachmentLimits.chunkBytes);
      return [...new Uint8Array(data as ArrayBuffer)];
    });
    expect(new Uint8Array(received)).toEqual(bytes);
    expect(invoke).not.toHaveBeenCalledWith('abort_attachment', expect.anything());
  },
);

test('unreadable browser File aborts local staging with an actionable error', async () => {
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'attachment_platform'
      ? false
      : command === 'begin_attachment'
        ? 'upload'
        : undefined,
  );
  const { api } = await import('../src/lib/api');
  const file = {
    name: 'broken.txt',
    size: 1,
    slice: () => ({
      arrayBuffer: async () => {
        throw new Error('File no longer readable');
      },
    }),
  } as unknown as File;
  await expect(api.ingestAttachment(file)).rejects.toThrow('Could not ingest broken.txt');
  expect(invoke).toHaveBeenCalledWith('abort_attachment', { id: 'upload' });
  expect(vi.mocked(invoke).mock.calls.some(([name]) => name === 'finish_attachment')).toBe(false);
});

test('attachment IDs and branch identity use structured command arguments', async () => {
  const { api } = await import('../src/lib/api');
  await api.send('chat', 'Question', false, ['a', 'b'], [], undefined, 'operation');
  expect(invoke).toHaveBeenCalledWith('send_chat', {
    conversationId: 'chat',
    operationId: 'operation',
    content: 'Question',
    retry: false,
    attachmentIds: ['a', 'b'],
  });
  await api.branch('chat', 'message');
  expect(invoke).toHaveBeenCalledWith('branch_conversation', {
    conversationId: 'chat',
    messageId: 'message',
  });
});

test('edited branching uses an optional structured argument without changing ordinary branching', async () => {
  const { api } = await import('../src/lib/api');
  await api.branch('source', 'user', '  exact\ntext  ');
  expect(invoke).toHaveBeenCalledWith('branch_conversation', {
    conversationId: 'source',
    messageId: 'user',
    editedContent: '  exact\ntext  ',
  });
});
