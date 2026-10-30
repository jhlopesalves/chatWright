import type { Message, StreamEvent } from './types';

export interface StreamState {
  messageId: string;
  text: string;
  status: 'partial';
  error: string | null;
  webStatus?: string | null;
}

/** Only transient generation data lives here; SQLite remains the message source. */
export function appendStreamDelta(states: Map<string, StreamState>, event: StreamEvent): void {
  const previous = states.get(event.conversationId);
  states.set(event.conversationId, {
    messageId: event.messageId,
    text: (previous?.messageId === event.messageId ? previous.text : '') + event.delta,
    status: 'partial',
    error: null,
    webStatus:
      event.webStatus === undefined
        ? previous?.messageId === event.messageId
          ? previous.webStatus
          : null
        : event.webStatus,
  });
}

export function overlayStream(
  states: Map<string, StreamState>,
  conversationId: string,
  history: Message[],
): Message[] {
  const stream = states.get(conversationId);
  if (!stream) return history;
  return history.map((message) =>
    message.id === stream.messageId
      ? { ...message, content: stream.text, status: stream.status, error: stream.error }
      : message,
  );
}
