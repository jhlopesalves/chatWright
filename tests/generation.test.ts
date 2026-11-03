import { beforeEach, afterEach, expect, test, vi } from 'vitest';
import { get } from 'svelte/store';
import { listen } from '@tauri-apps/api/event';
import { createGenerationController } from '../src/lib/generation';
import type { StreamEvent } from '../src/lib/types';
import { api } from '../src/lib/api';
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
let receive: (event: { payload: StreamEvent }) => Promise<void>;
const stop = vi.fn();
beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  vi.mocked(listen).mockImplementation(async (_name, callback) => {
    receive = callback as typeof receive;
    return stop;
  });
});
afterEach(() => vi.useRealTimers());
function event(patch: Partial<StreamEvent> = {}) {
  return {
    payload: {
      conversationId: 'a',
      messageId: 'answer',
      delta: 'word ',
      done: false,
      error: null,
      ...patch,
    },
  };
}
test('delta bursts are rendered at a bounded cadence without losing conversation isolation', async () => {
  const flush = vi.fn();
  const controller = createGenerationController(flush, vi.fn(), vi.fn());
  await controller.start();
  for (let i = 0; i < 50; i++) await receive(event());
  await receive(event({ conversationId: 'b', messageId: 'other', delta: 'other chat' }));
  expect(flush).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(120);
  expect(flush).toHaveBeenCalledOnce();
  expect(controller.streams.get('a')?.text).toBe('word '.repeat(50));
  expect(controller.streams.get('b')?.text).toBe('other chat');
  controller.dispose();
});
test('finalisation waits for persistence reconciliation and ignores duplicated or late stream events', async () => {
  let finish!: () => void;
  const complete = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  const controller = createGenerationController(vi.fn(), complete, vi.fn());
  await controller.start();
  await receive(event());
  const done = receive(event({ done: true, delta: '' }));
  expect(get(controller.phases).get('a')).toBe('finalising');
  await receive(event({ done: true, delta: '' }));
  await receive(event({ delta: 'late' }));
  expect(complete).toHaveBeenCalledOnce();
  finish();
  await done;
  expect(get(controller.phases).get('a')).toBe('idle');
  expect(controller.streams.has('a')).toBe(false);
  await receive(event({ delta: 'later' }));
  expect(controller.streams.has('a')).toBe(false);
  controller.dispose();
});
test('disposing while the native listener installs releases it and suppresses pending work', async () => {
  let finish!: (cleanup: () => void) => void;
  vi.mocked(listen).mockImplementationOnce((_name, callback) => {
    receive = callback as typeof receive;
    return new Promise((resolve) => {
      finish = resolve;
    });
  });
  const flush = vi.fn();
  const controller = createGenerationController(flush, vi.fn(), vi.fn());
  const started = controller.start();
  controller.dispose();
  finish(stop);
  await started;
  expect(stop).toHaveBeenCalledOnce();
  await receive(event());
  await vi.advanceTimersByTimeAsync(200);
  expect(flush).not.toHaveBeenCalled();
});

test('generation cancellation does not conceal an authoritative persistence failure', async () => {
  vi.spyOn(api, 'stop').mockResolvedValueOnce();
  const controller = createGenerationController(vi.fn(), vi.fn(), vi.fn());
  await controller.start();
  await controller.stop('a');
  await receive(
    event({ done: true, error: 'Could not save the response locally: fixture', delta: '' }),
  );
  expect(get(controller.phases).get('a')).toBe('error');
  controller.dispose();
});
