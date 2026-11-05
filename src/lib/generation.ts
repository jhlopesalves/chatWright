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
  type Operation = {
    id: string;
    draftId: string;
    nativeId?: string;
    cancelled: boolean;
    acknowledged: boolean;
    terminal: boolean;
    done: Promise<void>;
    cleanupError?: unknown;
  };
  const operations = new Map<string, Operation>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let unlisten: (() => void) | undefined;
  const phase = (id: string, value: SendPhase) =>
    phases.update((old) => {
      if (disposed) return old;
      const next = new Map(old).set(id, value);
      // Retain current lifecycles; bound historical terminal UI entries only.
      for (const [key, state] of next) {
        if (next.size <= 256) break;
        if (['idle', 'error'].includes(state) && !operations.has(key)) next.delete(key);
      }
      return next;
    });
  function release(operation: Operation) {
    // Completion may beat the send acknowledgement. Keep cancellation evidence
    // until both paths have finished consulting it.
    if (!operation.acknowledged || !operation.terminal) return;
    for (const id of [operation.id, operation.draftId])
      if (operations.get(id) === operation) operations.delete(id);
  }
  async function stop(id: string) {
    const operation = operations.get(id);
    if (!operation) return;
    operation.cancelled = true;
    // Before permit acknowledgement cancellation is local: dispatch checks it
    // before using the returned permit. Afterwards Stop invalidates that exact
    // permit or signals its claimed reservation, regardless of command ordering.
    if (operation.nativeId) await api.stop(operation.id, operation.nativeId);
  }
  async function cancelAndWait(id: string) {
    const operation = operations.get(id);
    const current = get(phases).get(operation?.id ?? id);
    if (operation || (current && !['idle', 'error'].includes(current))) await stop(id);
    await operation?.done;
    if (operation?.cleanupError) throw operation.cleanupError;
    if (operation && deleted.has(id)) {
      operation.terminal = true;
      phase(id, 'idle');
      release(operation);
    }
  }
  async function receive({ payload }: { payload: StreamEvent }) {
    if (disposed) return;
    if (deleted.has(payload.conversationId)) {
      const operation = operations.get(payload.conversationId);
      if (payload.done && operation) {
        operation.terminal = true;
        release(operation);
      }
      return;
    }
    if (completed.has(payload.messageId)) return;
    if (payload.done) {
      completed.add(payload.messageId);
      const operation = operations.get(payload.conversationId);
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
          failed || (payload.error && !(operation?.cancelled && isCancellationError(payload.error)))
            ? 'error'
            : 'idle',
        );
        // Late send acknowledgements consult this set. Bound old terminal IDs.
        if (completed.size > 256) completed.delete(completed.values().next().value!);
        if (operation) {
          operation.terminal = true;
          release(operation);
        }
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
    wasStopped: (id: string) => operations.get(id)?.cancelled ?? false,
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
      if (
        disposed ||
        deleted.has(input.id) ||
        operations.has(input.id) ||
        (existing && !['idle', 'error'].includes(existing))
      )
        return false;
      let id = input.id;
      const draftId = id;
      let started = false;
      let committed = false;
      let accepted = false;
      let terminalPhase: SendPhase | undefined;
      let finish!: () => void;
      const operation: Operation = {
        id,
        draftId,
        cancelled: false,
        acknowledged: false,
        terminal: false,
        done: new Promise<void>((resolve) => {
          finish = resolve;
        }),
      };
      operations.set(id, operation);
      const checkCancelled = () => {
        if (operation.cancelled || deleted.has(draftId) || deleted.has(id) || disposed)
          throw new Error('Cancelled');
      };
      const dispatch = async <T>(request: (operationId: string) => Promise<T>): Promise<T> => {
        operation.nativeId = undefined;
        const operationId = await api.beginOperation();
        operation.nativeId = operationId;
        try {
          checkCancelled();
          return await request(operationId);
        } finally {
          // Claimed permits are owned and released by Reservation. This also
          // covers local cancellation and native argument/preflight failures.
          await api
            .releaseOperation(operationId)
            .catch((error) => console.error('Operation permit cleanup failed', error));
        }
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
          const result = await dispatch((operationId) =>
            api.startChat(
              {
                preparationId: draftId,
                operationId,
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
            ),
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
        const result = await dispatch((operationId) =>
          api.send(...args, modes, input.activitySurfaceId, operationId),
        );
        accepted = true;
        committed = true;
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
          operation.acknowledged = true;
          if (terminalPhase) {
            if (!accepted) operation.terminal = true;
            phase(id, accepted && !operation.terminal ? 'generating' : terminalPhase);
          }
          release(operation);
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
      operations.clear();
      completed.clear();
      deleted.clear();
      phases.set(new Map());
    },
  };
}
