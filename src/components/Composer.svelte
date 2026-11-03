<script lang="ts">
  import { onMount, tick } from 'svelte';
  import type { DraftAttachment } from '../lib/attachments';
  import { clipboardImages, selectAttachments } from '../lib/attachments';
  import type { SendPhase } from '../lib/generation';
  import AttachmentPicker from './AttachmentPicker.svelte';
  import Icon from './Icon.svelte';
  import CapabilityLauncher from './CapabilityLauncher.svelte';
  import type { Model, RequestMode, WebMode } from '../lib/types';
  export let modes: RequestMode[] = [];
  export let webMode: WebMode = 'off';
  export let model: Model | undefined = undefined;
  export let onModesChange: (modes: RequestMode[]) => void = () => {};
  export let onWebChange: (mode: WebMode) => void = () => {};
  let attachmentPicker: AttachmentPicker;
  function changeModes(next: RequestMode[]) {
    modes = next;
    onModesChange(next);
  }
  export let value = '';
  export let attachments: DraftAttachment[] = [];
  export let conversationId: string;
  export let phase: SendPhase = 'idle';
  export let webStatus: string | null = null;
  export let blocked = false;
  export let placeholder = 'Message assistant…';
  export let textSize = 'default';
  export let onChange: (value: string, attachments: DraftAttachment[]) => void;
  export let onSend: () => void;
  export let onStop: () => void;
  export let onError: (value: string) => void;
  let textarea: HTMLTextAreaElement;
  let dragDepth = 0;
  let composing = false;
  $: busy = !['idle', 'error'].includes(phase);
  $: preparing = phase === 'preparing_attachments' || phase === 'sending';
  $: status =
    phase === 'preparing_attachments'
      ? 'Preparing attachments…'
      : phase === 'sending'
        ? 'Sending…'
        : phase === 'finalising'
          ? 'Saving response…'
          : phase === 'generating'
            ? webStatus === 'searching'
              ? 'Searching the web…'
              : webStatus === 'reading'
                ? 'Reading sources…'
                : 'Generating…'
            : '';
  function resize() {
    if (!textarea) return;
    // Remove the previous height before measuring so deletion/restoration shrinks.
    textarea.style.height = 'auto';
    const maximum = parseFloat(getComputedStyle(textarea).maxHeight) || 240;
    textarea.style.height = `${Math.min(textarea.scrollHeight, maximum)}px`;
    textarea.style.overflowY = textarea.scrollHeight > maximum ? 'auto' : 'hidden';
  }
  $: if (value !== undefined && conversationId && textSize) tick().then(resize);
  onMount(() => {
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(resize);
    // Width changes, not textarea height, drive wrapping. Observe its parent.
    if (textarea?.parentElement) observer?.observe(textarea.parentElement);
    resize();
    return () => observer?.disconnect();
  });
  export function focus() {
    textarea?.focus();
  }
  function changed() {
    onChange(value, attachments);
    resize();
  }
  function addFiles(files: File[]) {
    if (preparing || !files.length) return;
    try {
      attachments = selectAttachments(attachments, files);
      onChange(value, attachments);
      onError('');
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  }
  function keydown(event: KeyboardEvent) {
    if (
      event.key === 'Enter' &&
      !event.shiftKey &&
      !event.isComposing &&
      !composing &&
      event.keyCode !== 229
    ) {
      event.preventDefault();
      if (!busy && !blocked) onSend();
    }
  }
  function paste(event: ClipboardEvent) {
    const files = clipboardImages(event.clipboardData);
    if (files.length) {
      event.preventDefault();
      addFiles(files);
    }
  }
</script>

<div
  class="composer-drop"
  class:drag-over={dragDepth > 0}
  role="group"
  aria-label="Message composer"
  ondragenter={(e) => {
    if (Array.from(e.dataTransfer?.types ?? []).includes('Files')) {
      e.preventDefault();
      dragDepth++;
    }
  }}
  ondragover={(e) => {
    if (Array.from(e.dataTransfer?.types ?? []).includes('Files')) e.preventDefault();
  }}
  ondragleave={() => (dragDepth = Math.max(0, dragDepth - 1))}
  ondrop={(e) => {
    e.preventDefault();
    dragDepth = 0;
    addFiles(Array.from(e.dataTransfer?.files ?? []));
  }}
>
  {#if status}<p class="generation-status" role="status">{status}</p>{/if}
  {#if dragDepth > 0}<p class="drop-hint">Drop files to attach</p>{/if}
  <div class="composer">
    <AttachmentPicker
      bind:this={attachmentPicker}
      {attachments}
      disabled={preparing}
      onChange={(files) => {
        attachments = files;
        onChange(value, files);
      }}
      {onError}
    />
    <textarea
      bind:this={textarea}
      bind:value
      oninput={changed}
      aria-label="Message"
      aria-describedby="composer-keyboard-hint"
      {placeholder}
      rows="1"
      disabled={preparing}
      onkeydown={keydown}
      onpaste={paste}
      oncompositionstart={() => (composing = true)}
      oncompositionend={() => (composing = false)}></textarea>
    <div class="composer-toolbar">
      <div class="composer-selections">
        <CapabilityLauncher
          {modes}
          {webMode}
          {model}
          disabled={preparing}
          capabilitiesDisabled={busy}
          onFiles={() => attachmentPicker.chooseFiles()}
          onModesChange={changeModes}
          {onWebChange}
        />
        {#each modes as mode (mode)}<button
            class="composer-chip"
            type="button"
            disabled={busy}
            aria-label={`Remove ${mode === 'study' ? 'Study' : 'Visual'} mode`}
            title={`Remove ${mode === 'study' ? 'Study' : 'Visual'} mode`}
            onclick={() => changeModes(modes.filter((m) => m !== mode))}
            ><span class="chip-symbol"
              ><Icon name={mode === 'study' ? 'book' : 'chart'} size={15} /></span
            ><span>{mode === 'study' ? 'Study' : 'Visual'}</span><span class="chip-remove"
              ><Icon name="close" size={11} /></span
            ></button
          >{/each}
        {#if webMode === 'auto'}<button
            class="composer-chip"
            type="button"
            disabled={busy}
            aria-label="Remove Web"
            title="Remove Web"
            onclick={() => onWebChange('off')}
            ><span class="chip-symbol"><Icon name="globe" size={15} /></span><span>Web</span><span
              class="chip-remove"><Icon name="close" size={11} /></span
            ></button
          >{/if}
      </div>
      {#if preparing || phase === 'generating'}<button
          class="stop send-button"
          type="button"
          onclick={onStop}><Icon name="stop" />Stop</button
        >
      {:else}<button
          class="primary send-button"
          type="button"
          aria-label="Send"
          title="Send message (Enter)"
          disabled={busy || blocked || (!value.trim() && !attachments.length)}
          onclick={onSend}><Icon name="send" /><span class="send-label">Send</span></button
        >{/if}
    </div>
  </div>
  <small id="composer-keyboard-hint" class="sr-only"
    >Enter to send · Shift+Enter for a new line</small
  >
</div>
