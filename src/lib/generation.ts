import { listen } from '@tauri-apps/api/event';
import { get, writable } from 'svelte/store';
import { appendStreamDelta, type StreamState } from './stream-state';
import type { StreamEvent } from './types';
import type { Attachment, Conversation, RequestMode } from './types';
import { api, errorText } from './api';
import type { DraftAttachment } from './attachments';
import type { createConversationSession } from './conversation-session';

export type SendPhase =
  'idle' | 'preparing_attachments' | 'sending' | 'generating' | 'finalising' | 'error';

/** Owns only transient provider state. Completion is reconciled from SQLite by
 * the caller; drafts and navigation never belong to this controller. */
export function createGenerationController(
  flush: () => void,
  complete: (event: StreamEvent) => Promise<void>,
  fail: (error: unknown) => void,
  settled: () => void = () => {},
) {
  const streams = new Map<string, StreamState>();
  const completed = new Set<string>();
  const deleted = new Set<string>();
  const phases = writable(new Map<string, SendPhase>());
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let unlisten: (() => void) | undefined;
  const phase = (id: string, value: SendPhase) =>
    phases.update((old) => new Map(old).set(id, value));
  async function receive({ payload }: { payload: StreamEvent }) {
    if (disposed || deleted.has(payload.conversationId) || completed.has(payload.messageId)) return;
    if (payload.done) {
      completed.add(payload.messageId);
      phase(payload.conversationId, 'finalising');
      flush();
      let failed = false;
      try {
        await complete(payload);
      } catch (error) {
        failed = true;
        fail(error);
      } finally {
        streams.delete(payload.conversationId);
        phase(payload.conversationId, payload.error || failed ? 'error' : 'idle');
        // Late send acknowledgements consult this set. Bound old terminal IDs.
        if (completed.size > 256) completed.delete(completed.values().next().value!);
      }
      if (!failed && !disposed) settled();
    } else {
      appendStreamDelta(streams, payload);
      phase(payload.conversationId, 'generating');
      if (!timer)
        timer = setTimeout(() => {
          timer = undefined;
          if (!disposed) flush();
        }, 120);
    }
  }
  return {
    streams,
    completed,
    deleted,
    phases,
    phase,
    /** Own the send lifecycle alongside stream finalisation. Session mutations
     * are delegated to its sole owner; the caller only supplies draft/UI hooks. */
    async send(
      input: {
        id: string;
        content: string;
        sentText: string;
        files: DraftAttachment[];
        retry: boolean;
        pending?: Conversation;
        modes?: RequestMode[];
        activitySurfaceId?: string;
      },
      hooks: {
        session: ReturnType<typeof createConversationSession>;
        consumeDraft: (id: string, files: DraftAttachment[], text: string) => void;
        onError: (error: string, id: string) => void;
        onRoute: (conversation: Conversation) => void;
        onAccepted?: () => void;
      },
    ) {
      const existing = get(phases).get(input.id);
      if (disposed || deleted.has(input.id) || (existing && !['idle', 'error'].includes(existing)))
        return false;
      let id = input.id;
      const draftId = id;
      let started = false;
      let committed = false;
      const ingested: Attachment[] = [];
      phase(id, input.files.length ? 'preparing_attachments' : 'sending');
      hooks.onError('', id);
      try {
        await hooks.session.ensureLatest(id);
        for (const file of input.files) ingested.push(await api.ingestAttachment(file.file));
        const attachmentIds = ingested.map((a) => a.id);
        phase(id, 'sending');
        if (input.pending) {
          if (deleted.has(draftId))
            throw new Error(
              'This unsaved chat was discarded before its attachments finished uploading.',
            );
          const pending = input.pending;
          const result = await api.startChat(
            {
              assistantId: pending.assistantId,
              folderId: pending.folderId,
              providerId: pending.providerId,
              modelId: pending.modelId,
              generationSettings: pending.generationSettings,
              webMode: pending.webMode ?? 'off',
            },
            input.content,
            attachmentIds,
            ...(input.modes?.length ? [input.modes] : []),
          );
          started = true;
          committed = true;
          hooks.consumeDraft(draftId, input.files, input.sentText);
          hooks.onAccepted?.();
          hooks.session.promote(draftId, result);
          phase(id, 'idle');
          id = result.conversation.id;
          phase(id, 'sending');
          hooks.onRoute(result.conversation);
        }
        const modes = input.retry || started ? [] : (input.modes ?? []);
        const args = [
          id,
          input.content,
          input.retry || started,
          started ? [] : attachmentIds,
        ] as const;
        const result = await (input.activitySurfaceId
          ? api.send(...args, modes, input.activitySurfaceId)
          : modes.length
            ? api.send(...args, modes)
            : api.send(...args));
        committed = true;
        if (!input.retry && !started) hooks.consumeDraft(draftId, input.files, input.sentText);
        if (!input.retry && !started) hooks.onAccepted?.();
        hooks.session.sent(id, result);
        if (!completed.has(result.assistant.id)) phase(id, 'generating');
        await hooks.session.refresh();
      } catch (error) {
        phase(id, 'error');
        streams.delete(id);
        hooks.onError(errorText(error), id);
        if (committed) {
          // An acknowledgement may fail after persistence: recover from a latest
          // bounded page rather than reconstructing or duplicating the turn.
          await hooks.session
            .recover(id)
            .catch((failure) =>
              hooks.onError(
                `${errorText(error)} Could not reload saved messages: ${errorText(failure)}`,
                id,
              ),
            );
        }
      } finally {
        if (!committed && ingested.length)
          await api
            .discardAttachments(ingested.map((a) => a.id))
            .catch((error) => console.error('Attachment cleanup failed', error));
      }
      return committed;
    },
    async start() {
      const stop = await listen<StreamEvent>('chat-stream', receive);
      if (disposed) stop();
      else unlisten = stop;
    },
    dispose() {
      disposed = true;
      unlisten?.();
      if (timer) clearTimeout(timer);
      streams.clear();
    },
  };
}
