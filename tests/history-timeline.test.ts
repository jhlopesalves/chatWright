import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import MessageTimeline from '../src/components/MessageTimeline.svelte';
import HistoryHarness from './HistoryHarness.svelte';
import { createConversationSession } from '../src/lib/conversation-session';
import { historyPage } from './history-fixture';
import { webMessage, webConversation } from './web-fixtures';
import type { MessagePageInput, ConversationPatch } from '../src/lib/types';
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
const message = (i: number) => ({
  ...webMessage,
  id: `m-${i}`,
  content: `Turn ${i}`,
  web: null,
  attachments: [],
});
test('a 1,000-message conversation initially mounts 120, then earlier pages become available', async () => {
  const history = Array.from({ length: 1000 }, (_, i) => message(i));
  const backend = {
    messagePage: vi.fn(async (_id: string, input: MessagePageInput = {}) =>
      historyPage(history, input),
    ),
    conversations: vi.fn(async () => [webConversation]),
    updateConversation: vi.fn(async (_id: string, patch: ConversationPatch) => ({
      ...webConversation,
      ...patch,
    })),
    deleteConversation: vi.fn(async () => {}),
    branch: vi.fn(async () => webConversation),
  };
  const session = createConversationSession(new Map(), new Set(), backend);
  render(HistoryHarness, { session, id: webConversation.id });
  await screen.findByText('Turn 999');
  expect(document.querySelectorAll('[data-message-id]')).toHaveLength(120);
  expect(screen.queryByText('Turn 0')).toBeNull();
  await fireEvent.click(screen.getByRole('button', { name: 'Load earlier messages' }));
  await screen.findByText('Turn 760');
  expect(document.querySelectorAll('[data-message-id]')).toHaveLength(240);
  expect(backend.messagePage).toHaveBeenLastCalledWith(webConversation.id, {
    before: 'm-880',
    limit: 120,
  });
});
test('prepend geometry and later media/maths reflow preserve the same reading block', async () => {
  let resize!: ResizeObserverCallback;
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: ResizeObserverCallback) {
        resize = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  let height = 1000;
  let blockTop = 200;
  const view = render(MessageTimeline, {
    messages: [message(2)],
    models: [],
    conversationId: 'a',
    hasMoreBefore: true,
    onBranch: vi.fn(),
    onRetry: vi.fn(),
    onLoadBefore: async () => {
      height = 1400;
      blockTop = 600;
      await view.rerender({ messages: [message(1), message(2)] });
    },
  });
  await tick();
  const scroll = document.querySelector('.chat-scroll') as HTMLElement;
  const paragraph = document.querySelector('.markdown p') as HTMLElement;
  Object.defineProperty(scroll, 'scrollHeight', { get: () => height });
  Object.defineProperty(scroll, 'clientHeight', { value: 400 });
  paragraph.getBoundingClientRect = () =>
    ({ top: blockTop - scroll.scrollTop, bottom: blockTop - scroll.scrollTop + 100 }) as DOMRect;
  scroll.scrollTop = 200;
  await fireEvent.scroll(scroll);
  await fireEvent.click(screen.getByRole('button', { name: 'Load earlier messages' }));
  await waitFor(() => expect(scroll.scrollTop).toBe(600));
  expect(paragraph.getBoundingClientRect().top).toBe(0);
  height += 120;
  blockTop += 120;
  resize([], {} as ResizeObserver);
  expect(scroll.scrollTop).toBe(720);
  expect(paragraph.getBoundingClientRect().top).toBe(0);
});
test.each([false, true])('date boundary across prepended pages, midnight=%s', async (midnight) => {
  const previous = new Date(2026, 9, 7, 23, 59).toISOString();
  const current = new Date(
    2026,
    9,
    midnight ? 8 : 7,
    midnight ? 0 : 23,
    midnight ? 1 : 59,
  ).toISOString();
  const view = render(MessageTimeline, {
    messages: [{ ...message(2), createdAt: current }],
    models: [],
    conversationId: 'a',
    onBranch: vi.fn(),
    onRetry: vi.fn(),
  });
  await view.rerender({
    messages: [
      { ...message(1), createdAt: previous },
      { ...message(2), createdAt: current },
    ],
  });
  expect(document.querySelectorAll('.date-separator')).toHaveLength(midnight ? 2 : 1);
});
test.each([false, true])(
  'a late prepend cannot move a newly opened window, same conversation=%s',
  async (sameConversation) => {
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => {
      finish = resolve;
    });
    let height = 1000;
    const view = render(MessageTimeline, {
      messages: [message(2)],
      models: [],
      conversationId: 'a',
      hasMoreBefore: true,
      onBranch: vi.fn(),
      onRetry: vi.fn(),
      onLoadBefore: () => pending,
    });
    await tick();
    const scroll = document.querySelector('.chat-scroll') as HTMLElement;
    Object.defineProperty(scroll, 'scrollHeight', { get: () => height });
    Object.defineProperty(scroll, 'clientHeight', { value: 400 });
    scroll.scrollTop = 100;
    await fireEvent.scroll(scroll);
    await fireEvent.click(screen.getByRole('button', { name: 'Load earlier messages' }));
    height = 2500;
    await view.rerender({
      conversationId: sameConversation ? 'a' : 'b',
      loading: true,
      messages: [],
      hasMoreBefore: false,
    });
    await view.rerender({ loading: false, messages: [message(99)] });
    await tick();
    expect(scroll.scrollTop).toBe(2500);
    finish();
    await tick();
    await tick();
    expect(scroll.scrollTop).toBe(2500);
  },
);
test('exact search target receives focus and temporary text/outline feedback', async () => {
  vi.useFakeTimers();
  const view = render(MessageTimeline, {
    messages: [message(699), message(700), message(701)],
    models: [],
    conversationId: 'a',
    targetMessageId: 'm-700',
    hasMoreBefore: true,
    hasMoreAfter: true,
    onBranch: vi.fn(),
    onRetry: vi.fn(),
  });
  await tick();
  await vi.advanceTimersByTimeAsync(0);
  await tick();
  const target = document.querySelector('[data-message-id="m-700"]')!;
  expect(document.activeElement).toBe(target);
  expect(target.classList.contains('search-target')).toBe(true);
  expect(screen.getByText('Search match')).toBeTruthy();
  await vi.advanceTimersByTimeAsync(3500);
  expect(target.classList.contains('search-target')).toBe(false);
  expect(screen.queryByText('Search match')).toBeNull();
  view.unmount();
});
