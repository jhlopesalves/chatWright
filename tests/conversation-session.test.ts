import { expect, test, vi } from 'vitest';
import { get } from 'svelte/store';
import { createConversationSession, HISTORY_PAGE_SIZE } from '../src/lib/conversation-session';
import { historyPage } from './history-fixture';
import { webConversation, webMessage } from './web-fixtures';
import type { Message, MessagePage, MessagePageInput, ConversationPatch } from '../src/lib/types';

const history = Array.from({ length: 1000 }, (_, i): Message => ({
  ...webMessage,
  id: `m-${i}`,
  conversationId: webConversation.id,
  content: `Turn ${i}`,
}));
function fixture() {
  const backend = {
    conversations: vi.fn(async () => [webConversation]),
    messagePage: vi.fn(async (_id: string, input: MessagePageInput = {}) =>
      historyPage(history, input),
    ),
    updateConversation: vi.fn(async (_id: string, patch: ConversationPatch) => ({
      ...webConversation,
      ...patch,
    })),
    deleteConversation: vi.fn(async () => {}),
    branch: vi.fn(async () => ({ ...webConversation, id: 'branch' })),
  };
  const session = createConversationSession(new Map(), new Set(), backend);
  session.initialise([webConversation]);
  return { session, backend };
}
test('pending preparation cannot promote a discarded workspace from a stale acknowledgement', async () => {
  const { session } = fixture();
  const id = session.newChat(webConversation);
  await session.open(id);
  await session.remove(id);
  session.promote(id, { conversation: { ...webConversation, id: 'stale' }, user: webMessage });
  expect(get(session).pending).toEqual([]);
  expect(get(session).conversations.some((c) => c.id === 'stale')).toBe(false);
  expect(get(session).selectedId).toBeNull();
});
test('pending discard confirmed after promotion removes the authoritative conversation', async () => {
  const { session, backend } = fixture();
  const id = session.newChat(webConversation);
  await session.open(id);
  session.promote(id, { conversation: { ...webConversation, id: 'accepted' }, user: webMessage });
  await session.remove(id);
  expect(backend.deleteConversation).toHaveBeenCalledExactlyOnceWith('accepted');
  expect(get(session).conversations.some((c) => c.id === 'accepted')).toBe(false);
  expect(get(session).selectedId).toBeNull();
});
test('latest page is bounded; repeated prepends recover every ordered identity exactly once', async () => {
  const { session, backend } = fixture();
  await session.open(webConversation.id);
  expect(get(session).page.messages).toHaveLength(HISTORY_PAGE_SIZE);
  expect(get(session).page.messages[0].id).toBe('m-880');
  while (get(session).page.hasMoreBefore) await session.loadMore('before');
  expect(get(session).page.messages.map((m) => m.id)).toEqual(history.map((m) => m.id));
  expect(new Set(get(session).page.messages.map((m) => m.id)).size).toBe(1000);
  expect(backend.messagePage.mock.calls).toHaveLength(9);
});
test('search uses a bounded target window and shares both cursor directions with ordinary opening', async () => {
  const { session, backend } = fixture();
  await session.open(webConversation.id, 'm-700');
  expect(backend.messagePage).toHaveBeenLastCalledWith(webConversation.id, {
    around: 'm-700',
    limit: 120,
  });
  expect(get(session).page.messages).toHaveLength(120);
  expect(get(session).page.messages[59].id).toBe('m-700');
  expect(get(session).page.hasMoreAfter).toBe(true);
  await Promise.all([session.loadMore('before'), session.loadMore('after')]);
  expect(get(session).page.messages).toHaveLength(360);
  expect(get(session).page.messages[0].id).toBe('m-521');
  expect(get(session).page.messages.at(-1)?.id).toBe('m-880');
  await session.ensureLatest(webConversation.id);
  expect(get(session).page.messages).toHaveLength(120);
  expect(get(session).page.messages.at(-1)?.id).toBe('m-999');
});
test('stale navigation/page reads cannot overwrite a new selection or authoritative completion', async () => {
  const { session, backend } = fixture();
  let resolve!: (page: MessagePage) => void;
  backend.messagePage.mockImplementationOnce(
    () =>
      new Promise((r) => {
        resolve = r;
      }),
  );
  const old = session.open(webConversation.id);
  const completed = {
    ...webMessage,
    id: 'new-answer',
    conversationId: webConversation.id,
    content: 'Authoritative',
    reportedCostUsd: 0.12,
  };
  session.reconcile({
    conversation: { ...webConversation, title: 'Authoritative title' },
    message: completed,
  });
  resolve(historyPage(history));
  await old;
  expect(get(session).page.messages.at(-1)).toEqual(completed);
  await session.open(webConversation.id, 'm-700');
  expect(get(session).page.messages.some((m) => m.id === completed.id)).toBe(false);
  const more = session.loadMore('before');
  await session.open('other');
  await more;
  expect(get(session).selectedId).toBe('other');
  expect(get(session).page.messages).toHaveLength(120);
});
test('mutations use the single session owner and failed optimistic changes preserve unrelated records', async () => {
  const { session, backend } = fixture();
  await session.open(webConversation.id);
  const before = get(session).page.messages;
  await session.patch(webConversation.id, { pinned: true, folderId: 'f', archived: true });
  expect(get(session).conversations[0]).toMatchObject({
    pinned: true,
    folderId: 'f',
    archived: true,
  });
  expect(get(session).page.messages).toBe(before);
  backend.updateConversation.mockRejectedValueOnce(new Error('Offline'));
  await expect(session.patch(webConversation.id, { title: 'Bad rename' })).rejects.toThrow(
    'Offline',
  );
  expect(get(session).conversations[0].title).toBe(webConversation.title);
  await session.branch(webConversation.id, 'm-700');
  expect(backend.branch).toHaveBeenCalledWith(webConversation.id, 'm-700');
  expect(get(session).selectedId).toBe('branch');
  await session.remove('branch');
  expect(get(session).selectedId).toBeNull();
});
test('unloaded attachment requirements remain available to model compatibility checks', async () => {
  const { session, backend } = fixture();
  const stored = history.map((m, i) =>
    i
      ? m
      : {
          ...m,
          role: 'user' as const,
          attachments: [
            {
              id: 'old',
              originalName: 'old.png',
              kind: 'image' as const,
              mimeType: 'image/png',
              sizeBytes: 4,
              sha256: 'fixture',
              createdAt: m.createdAt,
            },
          ],
        },
  );
  backend.messagePage.mockImplementation(async (_id, input) => historyPage(stored, input));
  await session.open(webConversation.id);
  expect(get(session).page.messages.some((m) => m.id === 'm-0')).toBe(false);
  expect(get(session).page.historyInput).toEqual([{ kind: 'image', originalName: 'old.png' }]);
});
test('page failures stay local and permit an explicit retry', async () => {
  const { session, backend } = fixture();
  await session.open(webConversation.id);
  backend.messagePage.mockRejectedValueOnce(new Error('Database busy'));
  await session.loadMore('before');
  expect(get(session).historyError).toContain('Database busy');
  expect(get(session).page.messages).toHaveLength(120);
  expect(get(session).loadingBefore).toBe(false);
  await session.loadMore('before');
  expect(get(session).historyError).toBe('');
  expect(get(session).page.messages).toHaveLength(240);
});
