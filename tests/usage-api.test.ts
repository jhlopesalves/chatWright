import { afterEach, expect, test, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { api } from '../src/lib/api';
import { localUsagePeriod } from '../src/lib/usage';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => ({})) }));
afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
});

test.each(['day', 'month'] as const)(
  'the %s IPC query sends explicit local-calendar bounds',
  async (scope) => {
    vi.useFakeTimers();
    const now = new Date('2026-10-01T02:30:00.000Z');
    vi.setSystemTime(now);
    await api.usage(scope);
    expect(invoke).toHaveBeenCalledExactlyOnceWith('usage_summary', {
      scope,
      conversationId: null,
      ...localUsagePeriod(scope, now),
    });
  },
);

test('conversation IPC queries preserve their existing scope and do not require calendar bounds', async () => {
  await api.usage('conversation', 'chat');
  expect(invoke).toHaveBeenCalledExactlyOnceWith('usage_summary', {
    scope: 'conversation',
    conversationId: 'chat',
    since: null,
    until: null,
  });
});

test.each(['university', 'career', null])(
  'folder IPC patches the existing conversation with folderId=%s',
  async (folderId) => {
    await api.updateConversation('existing', { folderId });
    expect(invoke).toHaveBeenCalledExactlyOnceWith('update_conversation', {
      id: 'existing',
      patch: { folderId },
    });
  },
);
