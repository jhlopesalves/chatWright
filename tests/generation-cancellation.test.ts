import { beforeEach, expect, test, vi } from 'vitest';
import { get } from 'svelte/store';
import { listen } from '@tauri-apps/api/event';
import { api } from '../src/lib/api';
import { createGenerationController } from '../src/lib/generation';
import { createConversationSession } from '../src/lib/conversation-session';
import { historyPage } from './history-fixture';
import { webConversation, webMessage } from './web-fixtures';
import type { Attachment, SendResult, StartedChat, StreamEvent } from '../src/lib/types';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../src/lib/api', () => ({
  api: Object.fromEntries(
    [
      'conversations',
      'messagePage',
      'updateConversation',
      'deleteConversation',
      'branch',
      'startChat',
      'send',
      'stop',
      'beginOperation',
      'releaseOperation',
      'ingestAttachment',
      'discardAttachments',
    ].map((name) => [name, vi.fn()]),
  ),
  errorText: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(api.beginOperation).mockImplementation(async () => crypto.randomUUID());
  vi.mocked(api.releaseOperation).mockResolvedValue();
  vi.mocked(api.conversations).mockResolvedValue([webConversation]);
  vi.mocked(api.messagePage).mockResolvedValue(historyPage([]));
  vi.mocked(api.stop).mockResolvedValue();
  vi.mocked(api.deleteConversation).mockResolvedValue();
  vi.mocked(api.discardAttachments).mockResolvedValue();
});
function fixture(pending = false) {
  const complete = vi.fn(async (_event: StreamEvent) => {});
  const generation = createGenerationController(vi.fn(), complete, vi.fn());
  const session = createConversationSession(
    generation.streams,
    generation.deleted,
    api,
    generation.cancelAndWait,
  );
  session.initialise([webConversation]);
  const id = pending ? session.newChat(webConversation) : webConversation.id;
  const hooks = { session, consumeDraft: vi.fn(), onError: vi.fn(), onRoute: vi.fn() };
  const input = {
    id,
    content: 'question',
    sentText: 'question',
    files: [],
    retry: false,
    ...(pending ? { pending: get(session).pending[0] } : {}),
  };
  return { generation, session, id, hooks, input, complete };
}
const attachment: Attachment = {
  id: 'staged',
  originalName: 'notes.txt',
  kind: 'text',
  mimeType: 'text/plain',
  sizeBytes: 5,
  sha256: 'fixture',
  createdAt: '2026-11-03',
};

test.each([false, true])(
  'Stop before native reservation prevents provider dispatch and allows a fresh send (pending=%s)',
  async (pending) => {
    const f = fixture(pending);
    const permits = new Set<string>();
    let providerCalls = 0;
    let reservations = 0;
    let block = true;
    const entered = deferred<void>();
    const proceed = deferred<void>();
    let receive!: (event: { payload: StreamEvent }) => Promise<void>;
    vi.mocked(listen).mockImplementationOnce(async (_name, callback) => {
      receive = callback as typeof receive;
      return () => {};
    });
    await f.generation.start();
    vi.mocked(api.beginOperation).mockImplementation(async () => {
      const id = crypto.randomUUID();
      permits.add(id);
      return id;
    });
    vi.mocked(api.releaseOperation).mockImplementation(async (id) => {
      permits.delete(id);
    });
    vi.mocked(api.stop).mockImplementation(async (_id, operation) => {
      permits.delete(operation);
    });
    const claim = async (operation: string, delayed: boolean) => {
      if (block && delayed) {
        entered.resolve();
        await proceed.promise;
      }
      if (!permits.delete(operation)) throw new Error('Cancelled');
      reservations++;
    };
    const saved = { ...webConversation, id: pending ? 'accepted' : f.id };
    const assistant = {
      ...webMessage,
      conversationId: saved.id,
      id: 'answer',
      role: 'assistant' as const,
    };
    vi.mocked(api.startChat).mockImplementation(async (input) => {
      await claim(input.operationId, true);
      reservations--;
      return { conversation: saved, user: { ...webMessage, conversationId: saved.id } };
    });
    vi.mocked(api.send).mockImplementation(
      async (_id, _text, _retry, _files, _modes, _surface, operation) => {
        await claim(operation!, !pending);
        providerCalls++;
        reservations--;
        return { user: null, assistant };
      },
    );
    const send = f.generation.send(f.input, f.hooks);
    await entered.promise;
    expect(reservations).toBe(0);
    await f.generation.stop(f.id);
    proceed.resolve();
    expect(await send).toBe(false);
    expect(providerCalls).toBe(0);
    expect(reservations).toBe(0);
    expect(permits.size).toBe(0);
    expect(get(f.generation.phases).get(f.id)).toBe('idle');
    block = false;
    expect(await f.generation.send(f.input, f.hooks)).toBe(true);
    expect(providerCalls).toBe(1);
    await receive({
      payload: {
        conversationId: saved.id,
        messageId: assistant.id,
        delta: '',
        done: true,
        error: null,
      },
    });
    expect(get(f.generation.phases).get(saved.id)).toBe('idle');
    expect(f.generation.wasStopped(saved.id)).toBe(false);
    expect(permits.size).toBe(0);
    f.generation.dispose();
  },
);

test('Stop during permit creation releases its late acknowledgement without dispatching', async () => {
  const f = fixture();
  const entered = deferred<void>();
  const permit = deferred<string>();
  vi.mocked(api.beginOperation).mockImplementationOnce(() => {
    entered.resolve();
    return permit.promise;
  });
  const send = f.generation.send(f.input, f.hooks);
  await entered.promise;
  await f.generation.stop(f.id);
  permit.resolve('late-permit');
  expect(await send).toBe(false);
  expect(api.send).not.toHaveBeenCalled();
  expect(api.stop).not.toHaveBeenCalled();
  expect(api.releaseOperation).toHaveBeenCalledExactlyOnceWith('late-permit');
  expect(f.generation.wasStopped(f.id)).toBe(false);
  f.generation.dispose();
});

test('finalisation keeps cancellation evidence through a late send acknowledgement, then releases it', async () => {
  const f = fixture();
  const entered = deferred<void>();
  const acknowledgement = deferred<SendResult>();
  const persisted = deferred<void>();
  let receive!: (event: { payload: StreamEvent }) => Promise<void>;
  vi.mocked(listen).mockImplementationOnce(async (_name, callback) => {
    receive = callback as typeof receive;
    return () => {};
  });
  await f.generation.start();
  f.complete.mockImplementationOnce(() => persisted.promise);
  vi.mocked(api.send).mockImplementationOnce(() => {
    entered.resolve();
    return acknowledgement.promise;
  });
  const send = f.generation.send(f.input, f.hooks);
  await entered.promise;
  const completion = receive({
    payload: { conversationId: f.id, messageId: 'answer', delta: '', done: true, error: null },
  });
  expect(get(f.generation.phases).get(f.id)).toBe('finalising');
  await f.generation.stop(f.id);
  expect(f.generation.wasStopped(f.id)).toBe(true);
  persisted.resolve();
  await completion;
  expect(f.complete).toHaveBeenCalledOnce();
  expect(f.generation.wasStopped(f.id)).toBe(true);
  expect(await f.generation.send(f.input, f.hooks)).toBe(false);
  acknowledgement.resolve({ user: null, assistant: { ...webMessage, id: 'answer' } });
  expect(await send).toBe(true);
  expect(get(f.generation.phases).get(f.id)).toBe('idle');
  expect(f.generation.wasStopped(f.id)).toBe(false);
  vi.mocked(api.send).mockRejectedValueOnce('Cancelled');
  await f.generation.send(f.input, f.hooks);
  expect(api.send).toHaveBeenCalledTimes(2);
  f.generation.dispose();
});

test.each([false, true])(
  'generation cancellation during attachment preparation prevents dispatch and preserves the draft (pending=%s)',
  async (pending) => {
    const f = fixture(pending);
    const entered = deferred<void>();
    const upload = deferred<Attachment>();
    vi.mocked(api.ingestAttachment).mockImplementation(() => {
      entered.resolve();
      return upload.promise;
    });
    const send = f.generation.send(
      { ...f.input, files: [{ id: 'draft-file', file: new File(['notes'], 'notes.txt') }] },
      f.hooks,
    );
    await entered.promise;
    expect(get(f.generation.phases).get(f.id)).toBe('preparing_attachments');
    await f.generation.stop(f.id);
    upload.resolve(attachment);
    expect(await send).toBe(false);
    expect(api.startChat).not.toHaveBeenCalled();
    expect(api.send).not.toHaveBeenCalled();
    expect(api.discardAttachments).toHaveBeenCalledExactlyOnceWith(['staged']);
    expect(f.hooks.consumeDraft).not.toHaveBeenCalled();
    expect(f.hooks.onError.mock.calls).toEqual([['', f.id]]);
    expect(get(f.generation.phases).get(f.id)).toBe('idle');
    // No stale cancellation token suppresses a subsequent logical send.
    if (pending) vi.mocked(api.startChat).mockRejectedValueOnce('fixture retry preflight');
    else vi.mocked(api.send).mockRejectedValueOnce('fixture retry preflight');
    await f.generation.send(f.input, f.hooks);
    expect(pending ? api.startChat : api.send).toHaveBeenCalledOnce();
    f.generation.dispose();
  },
);

test('pending preparation Stop addresses the same identity as startChat and returns to idle without an alert', async () => {
  const f = fixture(true);
  const entered = deferred<void>();
  const prepared = deferred<StartedChat>();
  vi.mocked(api.startChat).mockImplementation(() => {
    entered.resolve();
    return prepared.promise;
  });
  const send = f.generation.send(f.input, f.hooks);
  await entered.promise;
  expect(api.startChat).toHaveBeenCalledWith(
    expect.objectContaining({ preparationId: f.id }),
    'question',
    [],
  );
  await f.generation.stop(f.id);
  expect(api.stop).toHaveBeenCalledExactlyOnceWith(f.id, expect.any(String));
  prepared.reject('Cancelled');
  expect(await send).toBe(false);
  expect(get(f.generation.phases).get(f.id)).toBe('idle');
  expect(f.hooks.onError.mock.calls).toEqual([['', f.id]]);
  expect(get(f.session).pending.map((c) => c.id)).toEqual([f.id]);
  expect(api.send).not.toHaveBeenCalled();
});

test('generation cancellation settles cleanup before an immediate resend can acquire the same identity', async () => {
  const f = fixture();
  const entered = deferred<void>();
  const upload = deferred<Attachment>();
  const cleaning = deferred<void>();
  const cleaned = deferred<void>();
  vi.mocked(api.ingestAttachment).mockImplementationOnce(() => {
    entered.resolve();
    return upload.promise;
  });
  vi.mocked(api.discardAttachments).mockImplementationOnce(() => {
    cleaning.resolve();
    return cleaned.promise;
  });
  const send = f.generation.send(
    { ...f.input, files: [{ id: 'draft-file', file: new File(['notes'], 'notes.txt') }] },
    f.hooks,
  );
  await entered.promise;
  await f.generation.stop(f.id);
  upload.resolve(attachment);
  await cleaning.promise;
  expect(get(f.generation.phases).get(f.id)).toBe('preparing_attachments');
  expect(await f.generation.send(f.input, f.hooks)).toBe(false);
  expect(api.send).not.toHaveBeenCalled();
  cleaned.resolve();
  await send;
  expect(get(f.generation.phases).get(f.id)).toBe('idle');
  const next = deferred<SendResult>();
  const dispatch = deferred<void>();
  vi.mocked(api.send).mockImplementationOnce(() => {
    dispatch.resolve();
    return next.promise;
  });
  const resend = f.generation.send(f.input, f.hooks);
  await dispatch.promise;
  await f.generation.stop(f.id);
  expect(api.stop).toHaveBeenLastCalledWith(f.id, expect.any(String));
  next.reject('Cancelled');
  await resend;
  expect(get(f.generation.phases).get(f.id)).toBe('idle');
});

test('pending preparation discard waits for stale acknowledgement cleanup and cannot resurrect or execute a provider', async () => {
  const f = fixture(true);
  await f.session.open(f.id);
  const entered = deferred<void>();
  const prepared = deferred<StartedChat>();
  const deleting = deferred<void>();
  const deleted = deferred<void>();
  const persisted = new Set<string>();
  vi.mocked(api.startChat).mockImplementation(() => {
    entered.resolve();
    return prepared.promise;
  });
  vi.mocked(api.deleteConversation).mockImplementation(async (id) => {
    deleting.resolve();
    await deleted.promise;
    persisted.delete(id);
  });
  const send = f.generation.send(f.input, f.hooks);
  await entered.promise;
  let removed = false;
  const remove = f.session.remove(f.id).then(() => {
    removed = true;
  });
  expect(f.generation.deleted.has(f.id)).toBe(true);
  expect(api.stop).toHaveBeenCalledWith(f.id, expect.any(String));
  persisted.add('accepted');
  prepared.resolve({ conversation: { ...webConversation, id: 'accepted' }, user: webMessage });
  await deleting.promise;
  expect(removed).toBe(false);
  expect(get(f.session).conversations.some((c) => c.id === 'accepted')).toBe(false);
  deleted.resolve();
  await Promise.all([send, remove]);
  expect(get(f.session).pending).toEqual([]);
  expect(get(f.session).selectedId).toBeNull();
  expect(get(f.session).conversations.some((c) => c.id === 'accepted')).toBe(false);
  expect(persisted.size).toBe(0);
  expect(api.send).not.toHaveBeenCalled();
  expect(f.hooks.onRoute).not.toHaveBeenCalled();
  expect(f.hooks.consumeDraft).not.toHaveBeenCalled();
  expect(get(f.generation.phases).get(f.id)).toBe('idle');
});

test('pending discard reports cleanup failure and does not silently finish leaving an accepted conversation', async () => {
  const f = fixture(true);
  const entered = deferred<void>();
  const prepared = deferred<StartedChat>();
  vi.mocked(api.startChat).mockImplementation(() => {
    entered.resolve();
    return prepared.promise;
  });
  vi.mocked(api.deleteConversation).mockRejectedValueOnce(new Error('database unavailable'));
  const send = f.generation.send(f.input, f.hooks);
  await entered.promise;
  const remove = expect(f.session.remove(f.id)).rejects.toThrow('database unavailable');
  prepared.resolve({ conversation: { ...webConversation, id: 'accepted' }, user: webMessage });
  await Promise.all([send, remove]);
  expect(f.hooks.onError).toHaveBeenLastCalledWith('database unavailable', f.id);
  expect(get(f.session).pending).toHaveLength(1);
  expect(api.send).not.toHaveBeenCalled();
});

test('deletion suppresses a stale send acknowledgement and leaves unrelated conversations usable', async () => {
  const f = fixture();
  await f.session.open(f.id);
  const entered = deferred<void>();
  const accepted = deferred<SendResult>();
  vi.mocked(api.send).mockImplementation(() => {
    entered.resolve();
    return accepted.promise;
  });
  const send = f.generation.send(f.input, f.hooks);
  await entered.promise;
  const remove = f.session.remove(f.id);
  accepted.resolve({
    user: webMessage,
    assistant: { ...webMessage, id: 'assistant', role: 'assistant' },
  });
  await Promise.all([send, remove]);
  expect(get(f.session).selectedId).toBeNull();
  expect(get(f.session).conversations).toEqual([]);
  expect(api.deleteConversation).toHaveBeenCalledExactlyOnceWith(f.id);
  expect(f.generation.wasStopped(f.id)).toBe(false);
  expect(get(f.generation.phases).get(f.id)).toBe('idle');
  const other = f.session.newChat(webConversation);
  await f.session.patch(other, { modelId: 'other-model' });
  expect(get(f.session).pending[0].modelId).toBe('other-model');
});
