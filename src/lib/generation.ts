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

export const isCancellationError = (error: string | null) =>
  error !== null && ['Cancelled', 'Generation stopped', 'Stopped by user'].includes(error);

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
  type Operation = { id: string; cancelled: boolean; done: Promise<void>; cleanupError?: unknown };
  const operations = new Map<string, Operation>();
  const stopped = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let unlisten: (() => void) | undefined;
  const phase = (id: string, value: SendPhase) =>
    phases.update((old) => new Map(old).set(id, value));
  async function stop(id: string) {
    const operation = operations.get(id);
    if (operation) operation.cancelled = true;
    const target = operation?.id ?? id;
    stopped.add(target);
    // Ingestion has no backend reservation yet; the local cancellation flag is
    // checked after each bounded upload and before any start/send IPC.
    if (get(phases).get(target) !== 'preparing_attachments') await api.stop(target);
  }
  async function cancelAndWait(id: string) {
    const operation = operations.get(id);
    const current = get(phases).get(operation?.id ?? id);
    if (operation || (current && !['idle', 'error'].includes(current))) await stop(id);
    await operation?.done;
    if (operation?.cleanupError) throw operation.cleanupError;
  }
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
        phase(
          payload.conversationId,
          failed ||
            (payload.error &&
              !(stopped.has(payload.conversationId) && isCancellationError(payload.error)))
            ? 'error'
            : 'idle',
        );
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
    stop,
    cancelAndWait,
    wasStopped: (id: string) => stopped.has(id),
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
      let terminalPhase: SendPhase | undefined;
      let finish!: () => void;
      const operation: Operation = {
        id,
        cancelled: false,
        done: new Promise<void>((resolve) => {
          finish = resolve;
        }),
      };
      operations.set(id, operation);
      stopped.delete(id);
      const checkCancelled = () => {
        if (operation.cancelled || deleted.has(draftId) || deleted.has(id) || disposed)
          throw new Error('Cancelled');
      };
      const discardAcceptedStart = async (savedId: string) => {
        try {
          await api.deleteConversation(savedId);
        } catch (error) {
          operation.cleanupError = error;
          throw error;
        }
      };
      const ingested: Attachment[] = [];
      phase(id, input.files.length ? 'preparing_attachments' : 'sending');
      hooks.onError('', id);
      try {
        await hooks.session.ensureLatest(id);
        checkCancelled();
        for (const file of input.files) {
          ingested.push(await api.ingestAttachment(file.file));
          checkCancelled();
        }
        const attachmentIds = ingested.map((a) => a.id);
        phase(id, 'sending');
        if (input.pending) {
          checkCancelled();
          const pending = input.pending;
          const result = await api.startChat(
            {
              preparationId: draftId,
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
          // A stale native acknowledgement must never revive a discarded draft.
          // If acceptance won the cancellation race, compensate before the
          // logical send settles (discard waits for this cleanup).
          if (operation.cancelled || deleted.has(draftId) || disposed) {
            await discardAcceptedStart(result.conversation.id);
            checkCancelled();
          }
          if (!hooks.session.promote(draftId, result)) {
            await discardAcceptedStart(result.conversation.id);
            throw new Error('Cancelled');
          }
          started = true;
          committed = true;
          hooks.consumeDraft(draftId, input.files, input.sentText);
          hooks.onAccepted?.();
          phase(id, 'idle');
          id = result.conversation.id;
          operation.id = id;
          operations.set(id, operation);
          phase(id, 'sending');
          hooks.onRoute(result.conversation);
        }
        checkCancelled();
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
        // Stop may have arrived before native dispatch installed its reservation.
        // Re-signal an accepted send; the worker also checks before provider I/O.
        if (operation.cancelled) await api.stop(id);
        if (!input.retry && !started) hooks.consumeDraft(draftId, input.files, input.sentText);
        if (!input.retry && !started) hooks.onAccepted?.();
        hooks.session.sent(id, result);
        if (!completed.has(result.assistant.id)) phase(id, 'generating');
        await hooks.session.refresh();
      } catch (error) {
        const cancelled =
          !operation.cleanupError &&
          (errorText(error) === 'Cancelled' ||
            operation.cancelled ||
            deleted.has(draftId) ||
            deleted.has(id));
        terminalPhase = cancelled ? 'idle' : 'error';
        streams.delete(id);
        if (!cancelled) hooks.onError(errorText(error), id);
        if (committed && !deleted.has(id)) {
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
        try {
          if (!committed && ingested.length)
            await api
              .discardAttachments(ingested.map((a) => a.id))
              .catch((error) => console.error('Attachment cleanup failed', error));
        } finally {
          if (operations.get(id) === operation) {
            operations.delete(id);
            if (terminalPhase) phase(id, terminalPhase);
          }
          if (operations.get(draftId) === operation) operations.delete(draftId);
          finish();
        }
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
