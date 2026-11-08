import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import App from '../src/App.svelte';
import { api } from '../src/lib/api';
import { webSettings, webUsage, webConversation } from './web-fixtures';
import { explorerModel, explorerModels } from './model-explorer-fixtures';
import type { Model, ProviderId } from '../src/lib/types';

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../src/lib/api', () => ({
  api: Object.fromEntries(
    [
      'settings',
      'assistants',
      'conversations',
      'folders',
      'models',
      'quickChatRoute',
      'usage',
      'refreshModels',
      'saveSettings',
      'messagePage',
    ].map((name) => [name, vi.fn()]),
  ),
  errorText: (error: unknown) => (error instanceof Error ? error.message : String(error)),
}));
const current = (model: Model): Model => ({
  ...model,
  fetchedAt: new Date().toISOString(),
  metadata: { catalogueRevision: 1 },
});
const router = current(explorerModel);
const direct = current(explorerModels[3]);
beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  vi.mocked(api.settings).mockResolvedValue(webSettings);
  vi.mocked(api.assistants).mockResolvedValue([]);
  vi.mocked(api.conversations).mockResolvedValue([]);
  vi.mocked(api.folders).mockResolvedValue([]);
  vi.mocked(api.models).mockResolvedValue([router, direct]);
  vi.mocked(api.quickChatRoute).mockResolvedValue(['openrouter', router.id]);
  vi.mocked(api.usage).mockResolvedValue(webUsage);
  vi.mocked(api.refreshModels).mockResolvedValue([router, direct]);
});
afterEach(cleanup);
async function openExplorer() {
  await userEvent.click(await screen.findByRole('button', { name: 'Explore models', exact: true }));
  return within(screen.getByRole('dialog', { name: 'Model Explorer' }));
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((accept, fail) => {
    resolve = accept;
    reject = fail;
  });
  return { promise, resolve, reject };
}

test('fresh legacy metadata upgrades once and absent optional facts do not trigger another launch refresh', async () => {
  let persisted: Model[] = [{ ...router, metadata: {} }, direct];
  vi.mocked(api.models).mockImplementation(async () => persisted);
  vi.mocked(api.refreshModels).mockImplementation(async () => {
    persisted = [router, direct];
    return persisted;
  });
  const first = render(App);
  await openExplorer();
  await waitFor(() => expect(api.refreshModels).toHaveBeenCalledExactlyOnceWith('openrouter'));
  expect(screen.getByRole('button', { name: 'Inspect Example: Atlas' })).toBeTruthy();
  first.unmount();
  render(App);
  await openExplorer();
  expect(api.refreshModels).toHaveBeenCalledOnce();
});

test('a failed upgrade preserves cached rows, retries on the next launch, and successful retry ends the upgrade cycle', async () => {
  let persisted: Model[] = [{ ...router, metadata: {} }, direct];
  vi.mocked(api.models).mockImplementation(async () => persisted);
  vi.mocked(api.refreshModels).mockRejectedValueOnce(new Error('Offline'));
  const first = render(App);
  const explorer = await openExplorer();
  expect((await explorer.findByRole('alert')).textContent).toContain(
    'OpenRouter catalogue refresh failed: Offline',
  );
  expect(explorer.getByRole('button', { name: 'Inspect Example: Atlas' })).toBeTruthy();
  first.unmount();
  vi.mocked(api.refreshModels).mockImplementation(async () => {
    persisted = [router, direct];
    return persisted;
  });
  const second = render(App);
  await openExplorer();
  await waitFor(() => expect(api.refreshModels).toHaveBeenCalledTimes(2));
  second.unmount();
  render(App);
  await openExplorer();
  expect(api.refreshModels).toHaveBeenCalledTimes(2);
});

test('providers refresh concurrently, merge only their own snapshots, and preserve independent errors until retry', async () => {
  const user = userEvent.setup();
  const pending = { openrouter: deferred<Model[]>(), openai: deferred<Model[]>() };
  vi.mocked(api.refreshModels).mockImplementation(
    (provider: ProviderId) => pending[provider].promise,
  );
  render(App);
  const explorer = await openExplorer();
  await user.click(explorer.getByRole('button', { name: 'Refresh OpenRouter models' }));
  expect(explorer.getByRole('button', { name: 'Refresh OpenRouter models' })).toHaveProperty(
    'disabled',
    true,
  );
  expect(explorer.getByRole('button', { name: 'Refresh OpenAI Direct models' })).toHaveProperty(
    'disabled',
    false,
  );
  await user.click(explorer.getByRole('button', { name: 'Refresh OpenAI Direct models' }));
  pending.openrouter.reject(new Error('Router unavailable'));
  const alert = await explorer.findByRole('alert');
  pending.openai.resolve([router, { ...direct, name: 'Refreshed direct' }]);
  await explorer.findByRole('button', { name: 'Inspect Refreshed direct' });
  expect(alert.textContent).toContain('Router unavailable');
  expect(explorer.getByRole('button', { name: 'Inspect Example: Atlas' })).toBeTruthy();
  vi.mocked(api.refreshModels).mockResolvedValueOnce([
    { ...router, name: 'Refreshed router' },
    direct,
  ]);
  await user.click(explorer.getByRole('button', { name: 'Refresh OpenRouter models' }));
  await explorer.findByRole('button', { name: 'Inspect Refreshed router' });
  expect(explorer.getByRole('button', { name: 'Inspect Refreshed direct' })).toBeTruthy();
  expect(explorer.queryByRole('alert')).toBeNull();
  expect(api.refreshModels).toHaveBeenCalledTimes(3);
});

test('a successful catalogue refresh neither clears nor inherits an unrelated application error', async () => {
  vi.mocked(api.conversations).mockResolvedValue([webConversation]);
  vi.mocked(api.messagePage).mockRejectedValueOnce(new Error('Unrelated history failure'));
  render(App);
  await screen.findAllByText('Unrelated history failure');
  const explorer = await openExplorer();
  await userEvent.click(explorer.getByRole('button', { name: 'Refresh OpenRouter models' }));
  await explorer.findByRole('button', { name: 'Inspect Example: Atlas' });
  expect(explorer.queryByRole('alert')).toBeNull();
  expect(screen.getAllByText('Unrelated history failure').length).toBeGreaterThan(0);
});

test('an unconfigured provider is not upgraded until configured', async () => {
  vi.mocked(api.settings).mockResolvedValue({ ...webSettings, hasOpenrouterKey: false });
  vi.mocked(api.models).mockResolvedValue([{ ...router, metadata: {} }, direct]);
  render(App);
  const explorer = await openExplorer();
  expect(api.refreshModels).not.toHaveBeenCalled();
  expect(explorer.getByRole('button', { name: 'Refresh OpenRouter models' })).toHaveProperty(
    'disabled',
    true,
  );
});

test('Settings joins an in-flight startup upgrade without issuing a duplicate refresh', async () => {
  const pending = deferred<Model[]>();
  vi.mocked(api.models).mockResolvedValue([{ ...router, metadata: {} }, direct]);
  vi.mocked(api.refreshModels).mockReturnValue(pending.promise);
  render(App);
  const user = userEvent.setup();
  await waitFor(() => expect(api.refreshModels).toHaveBeenCalledOnce());
  await user.click(screen.getByRole('button', { name: 'Settings', exact: true }));
  await user.click(screen.getByRole('button', { name: 'Providers', exact: true }));
  const provider = within(screen.getByRole('region', { name: 'OpenRouter settings' }));
  await user.click(provider.getByRole('button', { name: 'Refresh models', exact: true }));
  expect(api.refreshModels).toHaveBeenCalledOnce();
  pending.resolve([router, direct]);
  await waitFor(() =>
    expect(provider.getByRole('button', { name: 'Refresh models', exact: true })).toHaveProperty(
      'disabled',
      false,
    ),
  );
});
