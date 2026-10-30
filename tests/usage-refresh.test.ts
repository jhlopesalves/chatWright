import { expect, test, vi } from 'vitest';
import { get } from 'svelte/store';
import { createUsageRefresh } from '../src/lib/usage-refresh';

test('overlapping refresh requests coalesce and discard stale results', async () => {
  const reads: ((value: number) => void)[] = [];
  const load = vi.fn(() => new Promise<number>((resolve) => reads.push(resolve)));
  const usage = createUsageRefresh(load);
  const first = usage.refresh();
  await Promise.resolve();
  const second = usage.refresh();
  for (let i = 0; i < 20; i++) usage.refresh();
  expect(second).toBe(first);
  expect(load).toHaveBeenCalledOnce();
  reads[0](1);
  await Promise.resolve();
  expect(get(usage.value)).toBeNull();
  expect(load).toHaveBeenCalledTimes(2);
  reads[1](2);
  await first;
  expect(get(usage.value)).toBe(2);
  expect(load).toHaveBeenCalledTimes(2);
});
test('refresh failure is local; later authoritative reads recover and disposal blocks stale writes', async () => {
  const load = vi.fn(async () => 3).mockRejectedValueOnce(new Error('Unavailable'));
  const usage = createUsageRefresh(load);
  await usage.refresh();
  expect(get(usage.error)).toContain('Unavailable');
  await usage.refresh();
  expect(get(usage.value)).toBe(3);
  expect(get(usage.error)).toBe('');
  let finish!: (value: number) => void;
  load.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const pending = usage.refresh();
  await Promise.resolve();
  usage.dispose();
  finish(4);
  await pending;
  expect(get(usage.value)).toBe(3);
});
