import type { Message, MessagePage, MessagePageInput } from '../src/lib/types';
/** Synthetic database responses use the fixture's canonical ordered array. UI
 * callers receive a bounded window; the fixture retains full provider history. */
export function historyPage(history: Message[], input: MessagePageInput = {}): MessagePage {
  const limit = Math.max(1, Math.min(input.limit ?? 120, 150));
  let start = Math.max(0, history.length - limit);
  let end = history.length;
  if (input.before) {
    end = history.findIndex((m) => m.id === input.before);
    start = Math.max(0, end - limit);
  } else if (input.after) {
    start = history.findIndex((m) => m.id === input.after) + 1;
    end = Math.min(history.length, start + limit);
  } else if (input.around) {
    const target = history.findIndex((m) => m.id === input.around);
    if (target < 0) throw new Error('Target no longer exists');
    start = Math.max(0, target - Math.floor((limit - 1) / 2));
    end = Math.min(history.length, target + 1 + limit - 1 - Math.floor((limit - 1) / 2));
  }
  const messages = history.slice(start, end);
  const inputKinds = new Map(
    history
      .filter((m) => m.role === 'user' || m.status === 'complete')
      .flatMap((m) => m.attachments ?? [])
      .map((a) => [a.kind, { kind: a.kind, originalName: a.originalName }]),
  );
  return {
    messages,
    hasMoreBefore: start > 0,
    hasMoreAfter: end < history.length,
    beforeCursor: messages[0]?.id ?? null,
    afterCursor: messages.at(-1)?.id ?? null,
    historyInput: [...inputKinds.values()],
  };
}
