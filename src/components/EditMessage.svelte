<script lang="ts">
  import { onMount } from 'svelte';
  import { errorText } from '../lib/api';
  export let original: string;
  export let disabled = false;
  export let onCancel: () => void;
  export let onSend: (content: string) => Promise<void>;
  let content = original;
  let editor: HTMLTextAreaElement;
  let submitting = false;
  let error = '';
  $: blocked = disabled || submitting || !content.trim() || content === original;
  onMount(() => editor.focus());
  async function submit() {
    if (blocked) return;
    submitting = true;
    error = '';
    try {
      await onSend(content);
    } catch (failure) {
      error = errorText(failure);
    } finally {
      submitting = false;
    }
  }
  function keydown(event: KeyboardEvent) {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === 'Escape' && !submitting) {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    } else if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void submit();
    }
  }
</script>

<div class="historical-editor">
  <textarea
    bind:this={editor}
    bind:value={content}
    aria-label="Edit user message"
    aria-describedby="historical-edit-hint"
    rows="5"
    disabled={submitting}
    onkeydown={keydown}></textarea>
  <small id="historical-edit-hint" class="hint">Creates a new branch · Ctrl/Cmd+Enter to send</small
  >
  {#if error}<p class="error small" role="alert">{error}</p>{/if}
  <div class="historical-edit-actions">
    <button class="secondary" type="button" disabled={submitting} onclick={onCancel}>Cancel</button>
    <button class="primary" type="button" disabled={blocked} onclick={submit}
      >Send edited prompt</button
    >
  </div>
</div>
