import { expect, test } from 'vitest';
import { get } from 'svelte/store';
import { createActionDialog } from '../src/lib/action-dialog';
const request = {
  title: 'Change provider',
  description: 'Prior context may be sent.',
  confirmLabel: 'Change provider',
};
test('answers clear the active request and resolve exactly once', async () => {
  const dialog = createActionDialog();
  const pending = dialog.ask(request);
  expect(get(dialog.current)).toEqual(request);
  dialog.answer('confirmed');
  expect(get(dialog.current)).toBeNull();
  dialog.answer(null);
  expect(await pending).toBe('confirmed');
});
test('replacing or disposing an action cancels its pending operation', async () => {
  const dialog = createActionDialog();
  const first = dialog.ask(request);
  const second = dialog.ask({ ...request, title: 'Delete conversation' });
  expect(await first).toBeNull();
  expect(get(dialog.current)?.title).toBe('Delete conversation');
  dialog.dispose();
  expect(await second).toBeNull();
  expect(await dialog.ask(request)).toBeNull();
  expect(get(dialog.current)).toBeNull();
});
