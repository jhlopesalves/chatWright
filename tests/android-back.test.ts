import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { exit, onBackButtonPress } from '@tauri-apps/api/app';
import { isTauri } from '@tauri-apps/api/core';
import Dialog from '../src/components/Dialog.svelte';
import ArtifactPanel from '../src/components/ArtifactPanel.svelte';
import CapabilityLauncher from '../src/components/CapabilityLauncher.svelte';
import { api } from '../src/lib/api';
import { installAndroidBackHandler } from '../src/lib/android-back';

vi.mock('@tauri-apps/api/app', () => ({ exit: vi.fn(async () => {}), onBackButtonPress: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: vi.fn() }));
vi.mock('../src/lib/api', () => ({
  api: { artifactExecutionAvailable: vi.fn(async () => false) },
}));
let back: Parameters<typeof onBackButtonPress>[0];
let dispose = () => {};
const unregister = vi.fn(async () => {});
const onError = vi.fn();
const listener = { unregister } as Awaited<ReturnType<typeof onBackButtonPress>>;

beforeEach(() => {
  vi.mocked(api.artifactExecutionAvailable).mockResolvedValue(false);
  vi.mocked(isTauri).mockReturnValue(true);
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android; wv');
  vi.mocked(onBackButtonPress).mockImplementation(async (handler) => {
    back = handler;
    return listener;
  });
});
afterEach(async () => {
  dispose();
  dispose = () => {};
  await tick();
  cleanup();
  vi.resetAllMocks();
  vi.restoreAllMocks();
});

test.each(['browser', 'desktop'])('%s does not register an Android listener', (platform) => {
  if (platform === 'browser') vi.mocked(isTauri).mockReturnValue(false);
  else vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Linux x86_64');
  dispose = installAndroidBackHandler(onError);
  expect(onBackButtonPress).not.toHaveBeenCalled();
});

test('native Back preserves the real dialog unsaved-change and dismissal guards', async () => {
  const close = vi.fn();
  render(Dialog, { title: 'Settings', dirty: true, onClose: close });
  dispose = installAndroidBackHandler(onError);
  await tick();
  back({ canGoBack: false });
  expect(await screen.findByText('Discard unsaved changes?')).toBeTruthy();
  expect(close).not.toHaveBeenCalled();
  expect(exit).not.toHaveBeenCalled();
  // Back from the discard prompt returns to the editor, retaining the draft.
  back({ canGoBack: false });
  await waitFor(() => expect(screen.queryByText('Discard unsaved changes?')).toBeNull());
  expect(close).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Discard changes' }));
  expect(close).toHaveBeenCalledOnce();
  expect(exit).not.toHaveBeenCalled();
});

test('a focused popup handles Back before its containing dialog', async () => {
  const close = vi.fn();
  const dialog = render(Dialog, { title: 'Settings', onClose: close });
  const popup = document.createElement('button');
  popup.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      popup.remove();
    }
  });
  dialog.getByRole('dialog').append(popup);
  await tick();
  popup.focus();
  dispose = installAndroidBackHandler(onError);
  back({ canGoBack: false });
  expect(popup.isConnected).toBe(false);
  expect(close).not.toHaveBeenCalled();
  expect(exit).not.toHaveBeenCalled();
});

test.each(['focused', 'body', 'resized body'])(
  'Back dismisses the real capability menu with %s focus before activity exit',
  async (focus) => {
    render(CapabilityLauncher, {
      onFiles: vi.fn(),
      onModesChange: vi.fn(),
      onWebChange: vi.fn(),
    });
    const trigger = screen.getByRole('button', { name: 'Add files or choose a mode' });
    await fireEvent.click(trigger);
    await tick();
    if (focus !== 'focused') (document.activeElement as HTMLElement).blur();
    if (focus === 'resized body') await fireEvent(window, new Event('resize'));
    expect(screen.getByRole('menu', { name: 'Composer capabilities' })).toBeTruthy();
    if (focus !== 'focused') expect(document.activeElement).toBe(document.body);

    dispose = installAndroidBackHandler(onError);
    back({ canGoBack: false });
    await tick();
    expect(screen.queryByRole('menu')).toBeNull();
    expect(document.activeElement).toBe(trigger);
    expect(exit).not.toHaveBeenCalled();
  },
);

test('focus loss dismisses a nested capability menu before the dialog dirty guard', async () => {
  const close = vi.fn();
  const dialog = render(Dialog, { title: 'Settings', dirty: true, onClose: close });
  render(CapabilityLauncher, {
    target: dialog.getByRole('dialog'),
    props: { onFiles: vi.fn(), onModesChange: vi.fn(), onWebChange: vi.fn() },
  });
  await fireEvent.click(screen.getByRole('button', { name: 'Add files or choose a mode' }));
  await tick();
  (document.activeElement as HTMLElement).blur();
  expect(document.activeElement).toBe(document.body);
  dispose = installAndroidBackHandler(onError);
  back({ canGoBack: false });
  await tick();
  expect(screen.queryByRole('menu')).toBeNull();
  expect(screen.queryByText('Discard unsaved changes?')).toBeNull();
  expect(close).not.toHaveBeenCalled();
  back({ canGoBack: false });
  expect(await screen.findByText('Discard unsaved changes?')).toBeTruthy();
  expect(exit).not.toHaveBeenCalled();
});

test.each([false, true])(
  'a capability menu floats above a later nonmodal Artifact, with focus loss=%s',
  async (lostFocus) => {
    const close = vi.fn();
    render(CapabilityLauncher, {
      onFiles: vi.fn(),
      onModesChange: vi.fn(),
      onWebChange: vi.fn(),
    });
    render(ArtifactPanel, {
      artifact: { id: 'beside-chat', source: { html: '<p>Source</p>', css: '', javascript: '' } },
      overlay: false,
      onClose: close,
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add files or choose a mode' }));
    await tick();
    if (lostFocus) (document.activeElement as HTMLElement).blur();
    dispose = installAndroidBackHandler(onError);
    back({ canGoBack: false });
    await tick();
    expect(screen.queryByRole('menu')).toBeNull();
    expect(close).not.toHaveBeenCalled();
    expect(exit).not.toHaveBeenCalled();
  },
);

test('unhandled Back uses WebView history or finishes the Android activity', () => {
  const history = vi.spyOn(window.history, 'back').mockImplementation(() => {});
  dispose = installAndroidBackHandler(onError);
  back({ canGoBack: true });
  expect(history).toHaveBeenCalledOnce();
  expect(exit).not.toHaveBeenCalled();
  back({ canGoBack: false });
  expect(exit).toHaveBeenCalledExactlyOnceWith(0);
});

test.each([true, false])(
  'Back dismisses an Artifact with overlay=%s after native focus leaves the panel',
  async (overlay) => {
    const close = vi.fn();
    render(ArtifactPanel, {
      artifact: {
        id: 'android',
        source: { html: '<h1>Source only</h1>', css: '', javascript: '' },
      },
      overlay,
      onClose: close,
    });
    await tick();
    const outside = document.createElement('button');
    document.body.append(outside);
    outside.focus();
    dispose = installAndroidBackHandler(onError);
    back({ canGoBack: false });
    expect(close).toHaveBeenCalledOnce();
    expect(exit).not.toHaveBeenCalled();
    outside.remove();
  },
);

test('unmount before listener registration resolves unregisters and ignores late Back', async () => {
  let resolve!: (value: typeof listener) => void;
  vi.mocked(onBackButtonPress).mockReturnValueOnce(
    new Promise((done) => {
      resolve = done;
    }),
  );
  const remove = installAndroidBackHandler(onError);
  const handler = vi.mocked(onBackButtonPress).mock.calls[0][0];
  remove();
  resolve(listener);
  await waitFor(() => expect(unregister).toHaveBeenCalledOnce());
  handler({ canGoBack: false });
  expect(exit).not.toHaveBeenCalled();
});

test('native listener failures are reported', async () => {
  const error = new Error('Native listener unavailable');
  vi.mocked(onBackButtonPress).mockRejectedValueOnce(error);
  dispose = installAndroidBackHandler(onError);
  await waitFor(() => expect(onError).toHaveBeenCalledWith(error));
});
