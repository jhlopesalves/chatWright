import { exit, onBackButtonPress } from '@tauri-apps/api/app';
import { isTauri } from '@tauri-apps/api/core';

/** Let the focused popover or topmost dialog use its existing Escape/dirty guard. */
export function dismissForAndroidBack(): boolean {
  const escapeFrom = (target: EventTarget) =>
    !target.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
    );
  const focused = document.activeElement ?? document;
  // Resolve the overlay before dispatch: a window-level dialog handler would
  // otherwise consume Escape from body before a nested menu can receive it.
  const overlays = [
    ...document.querySelectorAll<HTMLElement>('[role="dialog"], [role="menu"], .artifact-panel'),
  ].filter((element) => {
    const style = getComputedStyle(element);
    return (
      !element.closest('[hidden], [inert]') &&
      style.display !== 'none' &&
      style.visibility !== 'hidden'
    );
  });
  // Non-inert menus float above their surfaces, including a side-by-side
  // Artifact that follows the composer in DOM order. Modal siblings are inert.
  const overlay =
    overlays.filter((element) => element.getAttribute('role') === 'menu').at(-1) ?? overlays.at(-1);
  // Keep focused controls' Escape behaviour inside the topmost surface. After
  // native focus loss, route directly to that surface's existing dismissal guard.
  return escapeFrom(overlay && !overlay.contains(focused) ? overlay : focused);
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
