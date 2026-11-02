<script lang="ts">
  import Icon from './Icon.svelte';
  import {
    attachmentAccept,
    fileSize,
    selectAttachments,
    type DraftAttachment,
  } from '../lib/attachments';
  export let attachments: DraftAttachment[] = [];
  export let disabled = false;
  export let onChange: (attachments: DraftAttachment[]) => void;
  export let onError: (error: string) => void;
  let picker: HTMLInputElement;
  function selected(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    try {
      onChange(selectAttachments(attachments, Array.from(input.files ?? [])));
    } catch (error) {
      onError(error instanceof Error ? error.message : String(error));
    }
    input.value = '';
  }
  function remove(id: string) {
    const item = attachments.find((a) => a.id === id);
    if (item?.previewUrl) URL.revokeObjectURL(item.previewUrl);
    onChange(attachments.filter((a) => a.id !== id));
  }
</script>

<input
  class="attachment-file-input"
  type="file"
  multiple
  accept={attachmentAccept}
  bind:this={picker}
  onchange={selected}
  tabindex="-1"
  aria-label="Choose attachments"
  {disabled}
/>
{#if attachments.length}
  <div class="attachment-list draft-attachments" aria-label="Draft attachments">
    {#each attachments as attachment (attachment.id)}
      <div class="attachment-card">
        {#if attachment.previewUrl}<img
            src={attachment.previewUrl}
            alt={attachment.file.name}
            class="attachment-thumbnail"
          />{/if}
        <div class="attachment-label">
          <strong>{attachment.file.name}</strong><small
            >{attachment.kind === 'pdf' ? 'PDF' : attachment.kind === 'image' ? 'Image' : 'Text'} · {fileSize(
              attachment.file.size,
            )}</small
          >
        </div>
        <button
          class="icon-button attachment-remove"
          type="button"
          {disabled}
          onclick={() => remove(attachment.id)}
          title={`Remove ${attachment.file.name}`}
          aria-label={`Remove ${attachment.file.name}`}><Icon name="close" size={16} /></button
        >
      </div>
    {/each}
  </div>
{/if}
<button
  class="icon-button attach-button"
  type="button"
  aria-label="Attach files"
  title="Attach files · paste images with Ctrl/Cmd+V"
  {disabled}
  onclick={() => picker.click()}><Icon name="paperclip" /></button
>
