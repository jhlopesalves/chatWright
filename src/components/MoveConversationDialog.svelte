<script lang="ts">
  import type { Conversation, Folder } from '../lib/types';
  import { errorText } from '../lib/api';
  import Dialog from './Dialog.svelte';

  export let conversation: Conversation;
  export let folders: Folder[];
  export let onMove: (id: string, folderId: string | null) => Promise<void>;
  export let onClose: () => void;

  let folderId = conversation.folderId;
  let saving = false;
  let error = '';

  function close() {
    if (!saving) onClose();
  }

  async function move() {
    if (saving || folderId === conversation.folderId) return;
    saving = true;
    error = '';
    try {
      await onMove(conversation.id, folderId);
      onClose();
    } catch (failure) {
      error = errorText(failure);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog title="Move conversation" onClose={close}>
  <p>Choose a folder for “{conversation.title}”.</p>
  {#if folders.length === 0}
    <p class="hint">No folders exist yet. Create a folder from the sidebar.</p>
  {/if}
  <fieldset disabled={saving}>
    <legend>Destination folder</legend>
    {#each [{ id: null, name: 'No folder' }, ...folders] as folder (folder.id)}
      <label class:selected={folderId === folder.id}>
        <input type="radio" name="destination-folder" value={folder.id} bind:group={folderId} />
        <span>{folder.name}</span>
      </label>
    {/each}
  </fieldset>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div slot="footer">
    <button class="secondary" type="button" disabled={saving} onclick={close}>Cancel</button>
    <button
      class="primary"
      type="button"
      disabled={saving || folderId === conversation.folderId}
      onclick={move}>{saving ? 'Moving…' : 'Move'}</button
    >
  </div>
</Dialog>

<style>
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
  legend {
    color: var(--color-text-secondary);
    font-size: var(--text-control);
    margin-bottom: 8px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    border-radius: var(--radius-row);
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  label.selected {
    background: var(--color-accent-subtle);
  }
  label input[type='radio'] {
    width: auto;
    margin: 0;
    padding: 0;
    flex-shrink: 0;
    accent-color: var(--color-accent);
  }
  label span {
    min-width: 0;
  }
</style>
