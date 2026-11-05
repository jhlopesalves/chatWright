import { get, writable } from 'svelte/store';
import { api } from './api';
import { overlayStream, type StreamState } from './stream-state';
import type {
  Conversation,
  ConversationPatch,
  Message,
  MessagePage,
  SendResult,
  StartChatInput,
  StartedChat,
} from './types';

export const HISTORY_PAGE_SIZE = 120;
export const emptyPage = (): MessagePage => ({
  messages: [],
  hasMoreBefore: false,
  hasMoreAfter: false,
  beforeCursor: null,
  afterCursor: null,
  historyInput: [],
});
interface SessionState {
  conversations: Conversation[];
  pending: Conversation[];
  selectedId: string | null;
  page: MessagePage;
  loading: boolean;
  loadingBefore: boolean;
  loadingAfter: boolean;
  historyError: string;
  targetId: string | null;
}
type SessionApi = Pick<
  typeof api,
  'conversations' | 'messagePage' | 'updateConversation' | 'deleteConversation' | 'branch'
>;

/** Single owner of navigation records, selection and the currently loaded contiguous
 * history window. Provider context remains Rust-owned; no visible-page data is sent
 * as inference history. Drafts, dialogs and transient generation state are separate. */
export function createConversationSession(
  streams: Map<string, StreamState>,
  deleted: Set<string>,
  backend: SessionApi = api,
  beforeRemove: (id: string) => Promise<void> = async () => {},
) {
  const state = writable<SessionState>({
    conversations: [],
    pending: [],
    selectedId: null,
    page: emptyPage(),
    loading: false,
    loadingBefore: false,
    loadingAfter: false,
    historyError: '',
    targetId: null,
  });
  const finals = new Map<string, Message>();
  const promotions = new Map<string, string>();
  const mutations = new Map<string, Promise<Conversation>>();
  let navigationRevision = 0;
  let selectionRevision = 0;
  let disposed = false;
  const snapshot = () => get(state);
  function upsert(conversation: Conversation) {
    if (disposed || deleted.has(conversation.id)) return;
    navigationRevision++;
    state.update((s) => ({
      ...s,
      conversations: [conversation, ...s.conversations.filter((c) => c.id !== conversation.id)],
    }));
  }
  async function refresh() {
    const revision = ++navigationRevision;
    const conversations = await backend.conversations();
    if (!disposed && revision === navigationRevision)
      state.update((s) => ({
        ...s,
        conversations: conversations.filter((c) => !deleted.has(c.id)),
      }));
  }
  function authoritative(
    page: MessagePage,
    id: string,
    latest: boolean,
    knownFinals = new Set<string>(),
  ): MessagePage {
    const messages = page.messages.map((m) => finals.get(m.id) ?? m);
    // A page read may have started before completion committed. Only a latest
    // window can append terminal messages; an older search window stays contiguous.
    if (latest)
      for (const message of finals.values())
        if (
          !knownFinals.has(message.id) &&
          message.conversationId === id &&
          !messages.some((m) => m.id === message.id)
        )
          messages.push(message);
    return { ...page, messages: overlayStream(streams, id, messages) };
  }
  async function open(id: string, targetId: string | null = null) {
    const revision = ++selectionRevision;
    const knownFinals = new Set(finals.keys());
    const pending = snapshot().pending.some((c) => c.id === id);
    state.update((s) => ({
      ...s,
      selectedId: id,
      targetId,
      page: emptyPage(),
      loading: !pending,
      loadingBefore: false,
      loadingAfter: false,
      historyError: '',
    }));
    if (pending) return;
    try {
      const page = await backend.messagePage(id, {
        limit: HISTORY_PAGE_SIZE,
        ...(targetId ? { around: targetId } : {}),
      });
      if (!disposed && revision === selectionRevision)
        state.update((s) => ({ ...s, page: authoritative(page, id, !targetId, knownFinals) }));
    } catch (error) {
      if (revision === selectionRevision)
        state.update((s) => ({ ...s, historyError: String(error) }));
      throw error;
    } finally {
      if (!disposed && revision === selectionRevision)
        state.update((s) => ({ ...s, loading: false }));
    }
  }
  async function loadMore(direction: 'before' | 'after') {
    const s = snapshot();
    const cursor = direction === 'before' ? s.page.beforeCursor : s.page.afterCursor;
    if (
      !s.selectedId ||
      s.loading ||
      !cursor ||
      (direction === 'before'
        ? s.loadingBefore || !s.page.hasMoreBefore
        : s.loadingAfter || !s.page.hasMoreAfter)
    )
      return;
    const revision = selectionRevision;
    const id = s.selectedId;
    const loadingKey = direction === 'before' ? 'loadingBefore' : 'loadingAfter';
    state.update((s) => ({ ...s, [loadingKey]: true, historyError: '' }));
    try {
      const page = authoritative(
        await backend.messagePage(id, { [direction]: cursor, limit: HISTORY_PAGE_SIZE }),
        id,
        false,
      );
      if (disposed || revision !== selectionRevision) return;
      state.update((s) => {
        const existing = new Set(s.page.messages.map((m) => m.id));
        const additions = page.messages.filter((m) => !existing.has(m.id));
        return {
          ...s,
          page: {
            ...s.page,
            historyInput: page.historyInput,
            messages:
              direction === 'before'
                ? [...additions, ...s.page.messages]
                : [...s.page.messages, ...additions],
            ...(direction === 'before'
              ? {
                  hasMoreBefore: page.hasMoreBefore,
                  beforeCursor: page.beforeCursor ?? s.page.beforeCursor,
                }
              : {
                  hasMoreAfter: page.hasMoreAfter,
                  afterCursor: page.afterCursor ?? s.page.afterCursor,
                }),
          },
        };
      });
    } catch (error) {
      if (revision === selectionRevision)
        state.update((s) => ({
          ...s,
          historyError: `Could not load ${direction === 'before' ? 'earlier' : 'newer'} messages: ${String(error)}`,
        }));
    } finally {
      if (!disposed && revision === selectionRevision)
        state.update((s) => ({ ...s, [loadingKey]: false }));
    }
  }
  function clearSelection() {
    selectionRevision++;
    state.update((s) => ({
      ...s,
      selectedId: null,
      targetId: null,
      page: emptyPage(),
      loading: false,
      loadingBefore: false,
      loadingAfter: false,
      historyError: '',
    }));
  }
  return {
    subscribe: state.subscribe,
    initialise(conversations: Conversation[]) {
      state.update((s) => ({ ...s, conversations }));
    },
    refresh,
    open,
    loadMore,
    upsert,
    async latest() {
      const s = snapshot();
      if (s.selectedId) await open(s.selectedId);
    },
    async recover(id: string) {
      if (snapshot().selectedId === id) await open(id);
    },
    async ensureLatest(id: string) {
      // A route change queued before Send must finish before generation snapshots
      // its route. The UI locks further route changes for the logical send.
      while (mutations.has(id)) await mutations.get(id)!.catch(() => {});
      if (snapshot().selectedId === id && snapshot().page.hasMoreAfter) await open(id);
    },
    newChat(input: StartChatInput): string {
      const now = new Date().toISOString();
      const chat: Conversation = {
        ...input,
        id: `pending:${crypto.randomUUID()}`,
        title: 'New conversation',
        pinned: false,
        archived: false,
        createdAt: now,
        updatedAt: now,
      };
      state.update((s) => ({ ...s, pending: [chat, ...s.pending] }));
      return chat.id;
    },
    async patch(id: string, patch: ConversationPatch) {
      if (disposed || deleted.has(id)) throw new Error('Conversation was deleted or closed');
      const s = snapshot();
      if (s.pending.some((c) => c.id === id)) {
        state.update((s) => ({
          ...s,
          pending: s.pending.map((c) => (c.id === id ? { ...c, ...patch } : c)),
        }));
        return snapshot().pending.find((c) => c.id === id)!;
      }
      // Queue dispatch, not just acknowledgement reconciliation: SQLite write
      // order must agree with caller order. Capture rollback state only when
      // this mutation starts, after its predecessor has reconciled or failed.
      const apply = async () => {
        if (disposed || deleted.has(id)) throw new Error('Conversation was deleted or closed');
        const previous = snapshot().conversations.find((c) => c.id === id);
        const optimistic = previous ? { ...previous, ...patch } : null;
        navigationRevision++;
        state.update((s) => ({
          ...s,
          conversations: s.conversations.map((c) => (c.id === id && optimistic ? optimistic : c)),
        }));
        try {
          const conversation = await backend.updateConversation(id, patch);
          // Stream completion can reconcile a newer row while this IPC result
          // is in transit. Only this patch's supplied fields belong to its ack.
          const current = snapshot().conversations.find((c) => c.id === id);
          const fields: Partial<Conversation> = {};
          for (const key of Object.keys(patch) as (keyof ConversationPatch)[])
            if (patch[key] !== undefined) Object.assign(fields, { [key]: conversation[key] });
          upsert(
            current
              ? {
                  ...current,
                  ...fields,
                  updatedAt:
                    current.updatedAt > conversation.updatedAt
                      ? current.updatedAt
                      : conversation.updatedAt,
                }
              : conversation,
          );
          return conversation;
        } catch (error) {
          if (!disposed && !deleted.has(id)) {
            navigationRevision++;
            state.update((s) => ({
              ...s,
              conversations: s.conversations.map((c) =>
                c === optimistic && previous ? previous : c,
              ),
            }));
          }
          throw error;
        }
      };
      const predecessor = mutations.get(id);
      const result = predecessor ? predecessor.then(apply, apply) : apply();
      mutations.set(id, result);
      try {
        return await result;
      } finally {
        if (mutations.get(id) === result) mutations.delete(id);
      }
    },
    async remove(id: string) {
      const originalId = id;
      id = promotions.get(id) ?? id;
      const pending = snapshot().pending.some((c) => c.id === id);
      // Suppress stale acknowledgements before waiting for bounded preparation.
      deleted.add(originalId);
      deleted.add(id);
      try {
        await beforeRemove(id);
        if (!pending) await backend.deleteConversation(id);
      } catch (error) {
        deleted.delete(originalId);
        deleted.delete(id);
        throw error;
      }
      streams.delete(id);
      navigationRevision++;
      state.update((s) => ({
        ...s,
        conversations: s.conversations.filter((c) => c.id !== id),
        pending: s.pending.filter((c) => c.id !== id),
      }));
      for (const [key, message] of finals) if (message.conversationId === id) finals.delete(key);
      for (const [pendingId, savedId] of promotions)
        if (savedId === id) promotions.delete(pendingId);
      if (snapshot().selectedId === id) clearSelection();
    },
    async branch(id: string, messageId: string, editedContent?: string) {
      const conversation = await (editedContent === undefined
        ? backend.branch(id, messageId)
        : backend.branch(id, messageId, editedContent));
      upsert(conversation);
      await open(conversation.id);
      return conversation;
    },
    promote(pendingId: string, result: StartedChat) {
      if (disposed || deleted.has(pendingId) || !snapshot().pending.some((c) => c.id === pendingId))
        return false;
      promotions.set(pendingId, result.conversation.id);
      upsert(result.conversation);
      state.update((s) => ({
        ...s,
        pending: s.pending.filter((c) => c.id !== pendingId),
        ...(s.selectedId === pendingId
          ? {
              selectedId: result.conversation.id,
              targetId: null,
              page: { ...emptyPage(), messages: [result.user] },
            }
          : {}),
      }));
      return true;
    },
    reconcile(result: { message: Message; conversation: Conversation }) {
      if (deleted.has(result.conversation.id) || disposed) return;
      finals.set(result.message.id, result.message);
      if (finals.size > 256) finals.delete(finals.keys().next().value!);
      upsert(result.conversation);
      state.update((s) => {
        if (s.selectedId !== result.conversation.id) return s;
        const existing = s.page.messages.some((m) => m.id === result.message.id);
        return {
          ...s,
          page: {
            ...s.page,
            messages: existing
              ? s.page.messages.map((m) => (m.id === result.message.id ? result.message : m))
              : s.page.hasMoreAfter
                ? s.page.messages
                : [...s.page.messages, result.message],
          },
        };
      });
    },
    sent(id: string, result: SendResult) {
      if (disposed || deleted.has(id)) return;
      state.update((s) => {
        if (s.selectedId !== id || s.page.hasMoreAfter) return s;
        const stream = streams.get(id);
        const assistant = finals.get(result.assistant.id) ?? {
          ...result.assistant,
          content:
            stream?.messageId === result.assistant.id ? stream.text : result.assistant.content,
        };
        return {
          ...s,
          page: {
            ...s.page,
            messages: [
              ...s.page.messages.filter((m) => m.id !== assistant.id && m.id !== result.user?.id),
              ...(result.user ? [result.user] : []),
              assistant,
            ],
            historyInput: [...s.page.historyInput, ...(result.user?.attachments ?? [])],
          },
        };
      });
    },
    flushStream() {
      state.update((s) => ({
        ...s,
        page: {
          ...s.page,
          messages: s.selectedId
            ? overlayStream(streams, s.selectedId, s.page.messages)
            : s.page.messages,
        },
      }));
    },
    assistantRemoved(id: string, removeChats: boolean) {
      const s = snapshot();
      const ids = [...s.conversations, ...s.pending]
        .filter((c) => c.assistantId === id)
        .map((c) => c.id);
      navigationRevision++;
      if (removeChats)
        for (const id of ids) {
          deleted.add(id);
          streams.delete(id);
        }
      const change = (chats: Conversation[]) =>
        removeChats
          ? chats.filter((c) => c.assistantId !== id)
          : chats.map((c) => (c.assistantId === id ? { ...c, assistantId: null } : c));
      state.update((s) => ({
        ...s,
        conversations: change(s.conversations),
        pending: change(s.pending),
      }));
      if (removeChats && s.selectedId && ids.includes(s.selectedId)) clearSelection();
      return ids;
    },
    folderRemoved(id: string) {
      const change = (chats: Conversation[]) =>
        chats.map((c) => (c.folderId === id ? { ...c, folderId: null } : c));
      navigationRevision++;
      state.update((s) => ({
        ...s,
        conversations: change(s.conversations),
        pending: change(s.pending),
      }));
    },
    dispose() {
      disposed = true;
      selectionRevision++;
      navigationRevision++;
      finals.clear();
      promotions.clear();
      mutations.clear();
    },
  };
}
