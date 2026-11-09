<script lang="ts">
  import Icon from './Icon.svelte';
  import { tick } from 'svelte';
  export let title: string;
  export let onClose: () => void;
  export let dirty = false;
  export let wide = false;
  export let initialFocus: 'control' | 'dialog' = 'control';
  export let showFooter = true;
  export let settingsLayout = false;
  export let usageLayout = false;
  export let explorerLayout = false;
  export let suspended = false;
  let dialog: HTMLDivElement;
  let previousFocus: HTMLElement | null = null;
  let confirmDiscard = false;
  let afterClose: (() => void) | undefined;
  /** Temporarily release modality without destroying the caller's browsing DOM. */
  function manageModal(_node: HTMLDivElement, paused: boolean) {
    let disabled: { element: HTMLElement; inert: boolean }[] = [];
    let resumeFocus: HTMLElement | null = null;
    let active = false;
    function release() {
      if (!active) return;
      active = false;
      for (const { element, inert } of disabled) element.inert = inert;
      disabled = [];
      if (previousFocus?.isConnected) previousFocus.focus();
      else document.querySelector<HTMLTextAreaElement>('textarea[aria-label="Message"]')?.focus();
    }
    function update(paused: boolean) {
      if (paused) {
        if (dialog.contains(document.activeElement))
          resumeFocus = document.activeElement as HTMLElement;
        release();
        return;
      }
      if (active) return;
      active = true;
      previousFocus = document.activeElement as HTMLElement | null;
      let ancestor: HTMLElement | null = dialog.parentElement;
      // Inert siblings at each level work for root dialogs and previews nested in messages.
      while (ancestor?.parentElement && ancestor !== document.body) {
        for (const sibling of Array.from(ancestor.parentElement.children)) {
          if (
            sibling !== ancestor &&
            sibling instanceof HTMLElement &&
            !['SCRIPT', 'STYLE'].includes(sibling.tagName)
          ) {
            disabled.push({ element: sibling, inert: sibling.inert });
            sibling.inert = true;
          }
        }
        ancestor = ancestor.parentElement;
      }
      tick().then(() => {
        if (!active) return;
        if (resumeFocus?.isConnected && visibleInDialog(resumeFocus)) resumeFocus.focus();
        else focusFirst();
      });
    }
    update(paused);
    return { update, destroy: release };
  }
  function close() {
    if (confirmDiscard) {
      keepEditing();
      return;
    }
    requestClose();
  }
  /** Settings navigation uses the same unsaved-change guard as ordinary close. */
  export function requestClose(next?: () => void) {
    afterClose = next;
    if (dirty) {
      confirmDiscard = true;
      tick().then(() => dialog?.querySelector<HTMLElement>('.keep-editing')?.focus());
    } else finishClose();
  }
  function finishClose() {
    const next = afterClose;
    afterClose = undefined;
    onClose();
    // Let this dialog restore its inert siblings before mounting a replacement.
    if (next) void tick().then(next);
  }
  function keepEditing() {
    confirmDiscard = false;
    afterClose = undefined;
    tick().then(focusFirst);
  }
  function focusFirst() {
    if (initialFocus === 'dialog') {
      dialog?.focus();
      return;
    }
    const target =
      dialog?.querySelector<HTMLElement>(
        '.dialog-body input:not(:disabled), .dialog-body textarea:not(:disabled), .dialog-body select:not(:disabled), .dialog-body button:not(:disabled)',
      ) ?? dialog?.querySelector<HTMLElement>('header button');
    target?.focus();
  }

  function visibleInDialog(element: HTMLElement): boolean {
    // CSS can hide an entire responsive pane; descendants still report their
    // own display value and must not become invisible focus-trap endpoints.
    let ancestor: HTMLElement | null = element;
    while (ancestor && ancestor !== dialog) {
      const style = getComputedStyle(ancestor);
      if (style.display === 'none' || style.visibility === 'hidden') return false;
      ancestor = ancestor.parentElement;
    }
    return true;
  }
  function keydown(event: KeyboardEvent) {
    if (suspended) return;
    if (
      document.querySelectorAll('.dialog').item(document.querySelectorAll('.dialog').length - 1) !==
      dialog
    )
      return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
    if (event.key === 'Tab') {
      const focusable = [
        ...dialog.querySelectorAll<HTMLElement>(
          'button:not(:disabled), input:not(:disabled):not([type=hidden]), textarea:not(:disabled), select:not(:disabled), a[href], summary, [tabindex]:not([tabindex="-1"])',
        ),
      ].filter((element) => {
        const closed = element.closest('details:not([open])');
        return (
          !element.closest('[hidden], [inert]') &&
          visibleInDialog(element) &&
          (!closed || closed.querySelector('summary') === element)
        );
      });
      if (!focusable.length) return;
      const first = focusable[0],
        last = focusable[focusable.length - 1];
      if (
        event.shiftKey &&
        (document.activeElement === first ||
          document.activeElement === dialog ||
          !dialog.contains(document.activeElement))
      ) {
        event.preventDefault();
        last.focus();
      } else if (
        !event.shiftKey &&
        (document.activeElement === last ||
          document.activeElement === dialog ||
          !dialog.contains(document.activeElement))
      ) {
        event.preventDefault();
        first.focus();
      }
    }
  }
</script>

<svelte:window onkeydown={keydown} />
<div
  class="modal-backdrop"
  class:settings-backdrop={settingsLayout}
  style:display={suspended ? 'none' : undefined}
  inert={suspended}
  role="presentation"
>
  <div
    bind:this={dialog}
    use:manageModal={suspended}
    class:wide
    class:settings-dialog={settingsLayout}
    class:usage-dialog={usageLayout}
    class:explorer-dialog={explorerLayout}
    class="dialog"
    role={suspended ? undefined : 'dialog'}
    tabindex="-1"
    aria-modal={suspended ? undefined : true}
    aria-label={title}
  >
    <header>
      <h2>{title}</h2>
      <button class="ghost" type="button" onclick={close} aria-label="Close"
        ><Icon name="close" /></button
      >
    </header>
    {#if confirmDiscard}
      <div class="dialog-body"><p>Discard unsaved changes?</p></div>
      <footer>
        <button class="secondary keep-editing" type="button" onclick={keepEditing}
          >Keep editing</button
        ><button class="danger-button" type="button" onclick={finishClose}>Discard changes</button>
      </footer>
    {:else}
      <div class="dialog-body"><slot /></div>
      {#if showFooter && $$slots.footer}<footer><slot name="footer" {close} /></footer>{/if}
    {/if}
  </div>
</div>
