import { exit, onBackButtonPress } from '@tauri-apps/api/app';
import { isTauri } from '@tauri-apps/api/core';

/** Let the focused popover or topmost dialog use its existing Escape/dirty guard. */
export function dismissForAndroidBack(): boolean {
  const escapeFrom = (target: EventTarget) =>
    !target.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
    );
  const focused = document.activeElement ?? document;
  // A focused popup gets first refusal, including popups outside a dialog's DOM.
  if (escapeFrom(focused)) return true;
  // Android can leave focus on body after an IME/overlay transition. Local
  // handlers (notably the Artifact panel) must still receive dismissal before
  // Back falls through to finishing the activity.
  const overlay = [...document.querySelectorAll<HTMLElement>('[role="dialog"], .artifact-panel')]
    .filter((element) => {
      const style = getComputedStyle(element);
      return (
        !element.closest('[hidden], [inert]') &&
        style.display !== 'none' &&
        style.visibility !== 'hidden'
      );
    })
    .at(-1);
  return !!overlay && !overlay.contains(focused) && escapeFrom(overlay);
}

/** Register only in Android's native WebView; dispose even if mounting ends
 * before the asynchronous native listener registration completes. */
export function installAndroidBackHandler(onError: (error: unknown) => void): () => void {
  if (!isTauri() || !/Android/i.test(navigator.userAgent)) return () => {};
  let disposed = false;
  let unregister: (() => Promise<void>) | undefined;
  const remove = () => void unregister?.().catch(onError);
  void onBackButtonPress(({ canGoBack }) => {
    if (disposed || dismissForAndroidBack()) return;
    if (canGoBack) window.history.back();
    else void exit(0).catch(onError);
  })
    .then((listener) => {
      unregister = () => listener.unregister();
      if (disposed) remove();
    })
    .catch(onError);
  return () => {
    disposed = true;
    remove();
  };
}
