<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { api, errorText } from '../lib/api';
  import { fileSize, attachmentLabel, isTextInput } from '../lib/attachments';
  import type { Attachment } from '../lib/types';
  import Dialog from './Dialog.svelte';
  import MarkdownContent from './MarkdownContent.svelte';
  import { textFileLanguage } from '../lib/markdown';
  export let attachment: Attachment;
  let card: HTMLDivElement;
  let thumbnail = '';
  let preview: string | null = null;
  let text = '';
  let raw = false;
  let shortened = false;
  let error = '';
  let previewOpen = false;
  let busy = false;
  let alive = true;
  const pdfAvailable = typeof navigator !== 'undefined' && navigator.pdfViewerEnabled === true;
  let request = 0;
  function close() {
    request++;
    previewOpen = false;
    if (preview?.startsWith('blob:')) URL.revokeObjectURL(preview);
    preview = null;
  }
  onDestroy(() => {
    alive = false;
    close();
  });
  onMount(() => {
    if (attachment.kind !== 'image') return;
    const load = () =>
      api
        .attachmentImage(attachment.id)
        .then((value) => {
          if (alive) thumbnail = value;
        })
        .catch((e) => {
          if (alive) error = errorText(e);
        });
    if (typeof IntersectionObserver === 'undefined') {
      void load();
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          observer.disconnect();
          void load();
        }
      },
      { rootMargin: '200px' },
    );
    observer.observe(card);
    return () => observer.disconnect();
  });
  async function openPreview() {
    previewOpen = true;
    busy = true;
    error = '';
    raw = false;
    const current = ++request;
    if (attachment.kind === 'pdf' && !pdfAvailable) {
      busy = false;
      return;
    }
    try {
      const value =
        attachment.kind === 'image'
          ? await api.attachmentImage(attachment.id, false)
          : await api.attachmentPreview(attachment.id);
      if (!alive || current !== request) return;
      if (attachment.kind === 'pdf') {
        const bytes = Uint8Array.from(atob(value), (character) => character.charCodeAt(0));
        preview = URL.createObjectURL(new Blob([bytes], { type: 'application/pdf' }));
      } else if (isTextInput(attachment.kind)) {
        text = value.slice(0, 64 * 1024);
        shortened = value.length > text.length;
      } else preview = value;
    } catch (e) {
      if (current === request && alive) error = errorText(e);
    } finally {
      if (current === request) busy = false;
    }
  }
</script>

<div class="attachment-card" class:image-card={attachment.kind === 'image'} bind:this={card}>
  {#if attachment.kind === 'image'}<button
      class="attachment-preview-button"
      type="button"
      onclick={openPreview}
      aria-label={`Preview ${attachment.originalName}`}
    >
      {#if thumbnail}<img
          src={thumbnail}
          alt={attachment.originalName}
          class="attachment-thumbnail"
          loading="lazy"
        />{:else}<span>Preview image</span>{/if}
    </button>{/if}
  <div class="attachment-label">
    <strong>{attachment.originalName}</strong><small
      >{attachmentLabel(attachment.kind)} · {fileSize(attachment.sizeBytes)}</small
    >
  </div>
  {#if attachment.kind !== 'image'}<button
      class="subtle"
      type="button"
      onclick={openPreview}
      aria-label={`Preview ${attachment.originalName}`}
      >{attachment.kind === 'text' || attachment.kind === 'pdf'
        ? 'Preview'
        : 'Preview extracted text'}</button
    >{/if}
  {#if error && !previewOpen}<p class="error small" role="alert">{error}</p>{/if}
</div>
{#if previewOpen}<Dialog title={attachment.originalName} onClose={close} wide>
    {#if busy}<p role="status">Loading preview…</p>
    {:else if error}<p class="error" role="alert">{error}</p>
    {:else if attachment.kind === 'image' && preview}<img
        class="attachment-full-preview"
        src={preview}
        alt={attachment.originalName}
      />
    {:else if attachment.kind === 'pdf'}
      {#if pdfAvailable && preview}
        <p class="hint">PDF preview uses this device's built-in viewer.</p>
        <!-- Sandboxed frames disable native PDF viewers. This URL contains only
           validated PDF bytes with an explicit application/pdf MIME type. -->
        <iframe class="pdf-preview" src={preview} title={`PDF preview: ${attachment.originalName}`}
        ></iframe>
      {:else}<p role="status">PDF preview is unavailable on this device.</p>{/if}
    {:else if isTextInput(attachment.kind)}
      {#if shortened}<p class="hint">
          Preview shortened to 65,536 characters. The model receives the complete input or an
          explicit error.
        </p>{/if}
      <div class="scope-switch" role="group" aria-label="Text preview format">
        <button aria-pressed={!raw} onclick={() => (raw = false)}>Rendered</button><button
          aria-pressed={raw}
          onclick={() => (raw = true)}>Raw text</button
        >
      </div>
      <div class="attachment-preview-content">
        {#if raw}<pre
            class="raw-preview">{text}</pre>{:else if attachment.mimeType === 'text/markdown'}<MarkdownContent
            content={text}
          />{:else}<MarkdownContent
            content={text}
            codeLanguage={textFileLanguage(attachment.originalName)}
          />{/if}
      </div>
    {/if}
  </Dialog>{/if}
