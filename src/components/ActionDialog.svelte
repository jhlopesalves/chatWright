<script lang="ts">
  import Dialog from './Dialog.svelte';

  export let title: string;
  export let description: string;
  export let confirmLabel: string;
  export let onCancel: () => void;
  export let onConfirm: (value: string) => void;
  export let destructive = false;
  export let inputLabel: string | null = null;
  export let initialValue = '';
  export let requiredPhrase: string | null = null;
  export let onDelete: (() => void) | undefined = undefined;
  let value = initialValue;
  $: valid =
    requiredPhrase !== null
      ? value === requiredPhrase
      : inputLabel !== null
        ? !!value.trim()
        : true;
  function confirmAction() {
    if (valid) onConfirm(value.trim());
  }
  function keydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && inputLabel !== null && requiredPhrase === null && valid) {
      event.preventDefault();
      confirmAction();
    }
  }
</script>

<Dialog {title} onClose={onCancel}>
  <p>{description}</p>
  {#if inputLabel}<label>{inputLabel}<input bind:value onkeydown={keydown} /></label>{/if}
  {#if requiredPhrase}<p class="hint">Type <strong>{requiredPhrase}</strong> to confirm.</p>{/if}
  <div slot="footer">
    {#if onDelete}<button class="secondary danger-text" type="button" onclick={onDelete}
        >Delete folder</button
      >{/if}
    <button class="secondary" type="button" onclick={onCancel}>Cancel</button>
    <button
      class:danger-button={destructive}
      class:primary={!destructive}
      type="button"
      disabled={!valid}
      onclick={confirmAction}>{confirmLabel}</button
    >
  </div>
</Dialog>
