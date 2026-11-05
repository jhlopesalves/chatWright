import { expect, test, vi } from 'vitest';
import { get } from 'svelte/store';
import { createConversationSession, HISTORY_PAGE_SIZE } from '../src/lib/conversation-session';
import { historyPage } from './history-fixture';
import { webConversation, webMessage } from './web-fixtures';
import type {
  Conversation,
  Message,
  MessagePage,
  MessagePageInput,
  ConversationPatch,
} from '../src/lib/types';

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

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

/** Model SQLite's field-specific writes independently from IPC delivery. */
function mutationFixture() {
  const f = fixture();
  const other = { ...webConversation, id: 'other' };
  const stored = new Map([webConversation, other].map((c) => [c.id, c]));
  const writes: Array<{
    id: string;
    patch: ConversationPatch;
    response: ReturnType<typeof deferred<Conversation>>;
    commit: () => Conversation;
  }> = [];
  f.session.initialise([...stored.values()]);
  f.backend.updateConversation.mockImplementation((id, patch) => {
    const response = deferred<Conversation>();
    writes.push({
      id,
      patch,
      response,
      commit() {
        const saved = { ...stored.get(id)!, ...patch };
        stored.set(id, saved);
        return saved;
      },
    });
    return response.promise;
  });
  return { ...f, stored, writes };
}

test('same-conversation patches order both database writes and acknowledgements', async () => {
  const { session, writes, stored } = mutationFixture();
  const id = webConversation.id;
  const pin = session.patch(id, { pinned: true });
  const model = session.patch(id, { modelId: 'new-model' });
  let readyToSend = false;
  const ready = session.ensureLatest(id).then(() => {
    readyToSend = true;
  });
  expect(writes).toHaveLength(1);
  expect(get(session).conversations.find((c) => c.id === id)?.pinned).toBe(true);
  writes[0].response.resolve(writes[0].commit());
  await pin;
  expect(readyToSend).toBe(false);
  expect(writes).toHaveLength(2);
  writes[1].response.resolve(writes[1].commit());
  await model;
  await ready;
  expect(readyToSend).toBe(true);
  expect(get(session).conversations.find((c) => c.id === id)).toEqual(stored.get(id));
  expect(stored.get(id)).toMatchObject({ pinned: true, modelId: 'new-model' });
});

test('rename, archive and folder move survive every earlier acknowledgement', async () => {
  const { session, writes, stored } = mutationFixture();
  const id = webConversation.id;
  const patches = [{ title: 'Renamed' }, { archived: true }, { folderId: 'folder' }];
  const pending = patches.map((patch) => session.patch(id, patch));
  for (let index = 0; index < pending.length; index++) {
    expect(writes).toHaveLength(index + 1);
    writes[index].response.resolve(writes[index].commit());
    await pending[index];
  }
  expect(get(session).conversations.find((c) => c.id === id)).toEqual(stored.get(id));
  expect(stored.get(id)).toMatchObject({ title: 'Renamed', archived: true, folderId: 'folder' });
});

test('failed patch rolls back before a queued change and the queue remains reusable', async () => {
  const { session, writes, stored } = mutationFixture();
  const id = webConversation.id;
  const failed = expect(session.patch(id, { title: 'Bad rename' })).rejects.toThrow('Offline');
  const valid = session.patch(id, { pinned: true });
  expect(writes).toHaveLength(1);
  writes[0].response.reject(new Error('Offline'));
  await failed;
  writes[1].response.resolve(writes[1].commit());
  await valid;
  expect(get(session).conversations.find((c) => c.id === id)).toEqual(stored.get(id));
  expect(stored.get(id)).toMatchObject({ title: webConversation.title, pinned: true });
  const next = session.patch(id, { modelId: 'next' });
  expect(writes).toHaveLength(3);
  writes[2].response.resolve(writes[2].commit());
  await next;
});

test('late patch acknowledgements preserve navigation and the other history window', async () => {
  const { session, writes } = mutationFixture();
  await session.open(webConversation.id);
  const patch = session.patch(webConversation.id, { title: 'Renamed' });
  await session.open('other', 'm-700');
  const selected = get(session);
  writes[0].response.resolve(writes[0].commit());
  await patch;
  expect(get(session)).toMatchObject({ selectedId: 'other', targetId: 'm-700', historyError: '' });
  expect(get(session).page).toBe(selected.page);
});

test('deletion suppresses in-flight acknowledgement and prevents queued writes', async () => {
  const { session, writes } = mutationFixture();
  const id = webConversation.id;
  const first = session.patch(id, { title: 'Renamed' });
  const queued = expect(session.patch(id, { archived: true })).rejects.toThrow('deleted');
  await session.remove(id);
  writes[0].response.resolve(writes[0].commit());
  await Promise.all([first, queued]);
  expect(writes).toHaveLength(1);
  expect(get(session).conversations.some((c) => c.id === id)).toBe(false);
});

test('slow conversation A does not block conversation B and stale refreshes are ignored', async () => {
  const { session, backend, writes, stored } = mutationFixture();
  const stale = deferred<Conversation[]>();
  backend.conversations.mockReturnValueOnce(stale.promise);
  const refresh = session.refresh();
  const a = session.patch(webConversation.id, { pinned: true });
  const b = session.patch('other', { modelId: 'new-model' });
  expect(writes).toHaveLength(2);
  writes[1].response.resolve(writes[1].commit());
  await b;
  expect(get(session).conversations.find((c) => c.id === 'other')).toEqual(stored.get('other'));
  stale.resolve([webConversation]);
  await refresh;
  expect(get(session).conversations.some((c) => c.id === 'other')).toBe(true);
  writes[0].response.resolve(writes[0].commit());
  await a;
});

test('patch acknowledgement cannot revert a conversation already reconciled from stream completion', async () => {
  const { session, writes, stored } = mutationFixture();
  const id = webConversation.id;
  const pin = session.patch(id, { pinned: true });
  const oldAcknowledgement = writes[0].commit();
  const completed = {
    ...oldAcknowledgement,
    title: 'Title from accepted turn',
    updatedAt: '2026-11-05T00:00:00Z',
  };
  stored.set(id, completed);
  session.reconcile({ conversation: completed, message: webMessage });
  writes[0].response.resolve(oldAcknowledgement);
  await pin;
  expect(get(session).conversations.find((c) => c.id === id)).toEqual(stored.get(id));
});

test('disposal rejects queued mutations and ignores an in-flight acknowledgement', async () => {
  const { session, writes } = mutationFixture();
  const id = webConversation.id;
  const first = session.patch(id, { pinned: true });
  const queued = expect(session.patch(id, { modelId: 'next' })).rejects.toThrow('closed');
  const before = get(session);
  session.dispose();
  writes[0].response.resolve(writes[0].commit());
  await Promise.all([first, queued]);
  expect(writes).toHaveLength(1);
  expect(get(session)).toBe(before);
});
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
