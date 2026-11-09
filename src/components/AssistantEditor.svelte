<script lang="ts">
  import type {
    Assistant,
    AssistantInput,
    GenerationSettings,
    Model,
    ProviderId,
  } from '../lib/types';
  import Dialog from './Dialog.svelte';
  import ModelPicker from './ModelPicker.svelte';
  import GenerationEditor from './GenerationEditor.svelte';
  import Avatar from './Avatar.svelte';
  import { normaliseModelChange } from '../lib/generation-settings';
  export let assistant: Assistant | null;
  export let models: Model[];
  export let configuredProviders: ProviderId[];
  export let onConfigureProviders: (() => void) | undefined = undefined;
  export let onSave: (input: AssistantInput) => Promise<void>;
  export let onClose: () => void;
  export let onDelete: ((assistant: Assistant) => Promise<void>) | undefined = undefined;
  export let onDeleteWithConversations: ((assistant: Assistant) => Promise<void>) | undefined =
    undefined;
  let dialog: Dialog;
  const initialModel = models.find((model) => configuredProviders.includes(model.providerId));
  let name = assistant?.name ?? '';
  let description = assistant?.description ?? '';
  let avatar = assistant?.avatar ?? '';
  let instructions = assistant?.instructions ?? '';
  let providerId: ProviderId = assistant?.providerId ?? initialModel?.providerId ?? 'openrouter';
  let modelId = assistant?.modelId ?? initialModel?.id ?? '';
  let generationSettings: GenerationSettings = { ...(assistant?.generationSettings ?? {}) };
  let error = '';
  let saving = false;
  const initial = JSON.stringify({
    name,
    description,
    avatar,
    instructions,
    providerId,
    modelId,
    generationSettings,
  });
  $: dirty =
    JSON.stringify({
      name,
      description,
      avatar,
      instructions,
      providerId,
      modelId,
      generationSettings,
    }) !== initial;
  function selectImage(event: Event) {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type) || file.size > 500_000) {
      error = 'Choose a PNG, JPEG or WebP image smaller than 500 KB.';
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      avatar = String(reader.result);
      error = '';
    };
    reader.readAsDataURL(file);
  }
  async function submit() {
    error = '';
    saving = true;
    try {
      await onSave({
        id: assistant?.id,
        name,
        description,
        avatar,
        instructions,
        providerId,
        modelId,
        generationSettings,
      });
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog
  bind:this={dialog}
  title={assistant ? 'Edit assistant' : 'New assistant'}
  {dirty}
  wide
  {onClose}
>
  <div class="two-fields">
    <label>Name<input bind:value={name} maxlength="100" placeholder="SQL Tutor" required /></label
    ><label
      >Avatar <span class="hint">Emoji or image</span>{#if avatar.startsWith('data:image/')}<div
          class="avatar-preview"
        >
          <Avatar value={avatar} fallback={name} /><button
            class="subtle"
            onclick={() => (avatar = '')}>Remove</button
          >
        </div>{:else}<input bind:value={avatar} maxlength="8" placeholder="Optional" />{/if}</label
    >
  </div>
  <label class="image-upload"
    >Use avatar image<input
      type="file"
      accept="image/png,image/jpeg,image/webp"
      onchange={selectImage}
    /></label
  >
  <label
    >Description<input bind:value={description} placeholder="Optional short description" /></label
  >
  <label
    >Custom instructions<textarea
      class="instructions"
      bind:value={instructions}
      placeholder="Describe how this assistant should behave in every conversation…"
    ></textarea></label
  >
  <span class="field-title">Default model</span><ModelPicker
    {models}
    {configuredProviders}
    {providerId}
    {modelId}
    onConfigureProviders={onConfigureProviders
      ? () => dialog.requestClose(onConfigureProviders)
      : undefined}
    onSelect={(provider, id) => {
      generationSettings = normaliseModelChange(
        generationSettings,
        models.find((model) => model.providerId === providerId && model.id === modelId),
        models.find((model) => model.providerId === provider && model.id === id),
      );
      providerId = provider;
      modelId = id;
    }}
  />
  <h3>Default generation settings</h3>
  <GenerationEditor
    settings={generationSettings}
    model={models.find((m) => m.providerId === providerId && m.id === modelId)}
    onChange={(value) => (generationSettings = value)}
  />
  {#if error}<p class="error">{error}</p>{/if}
  <div slot="footer" let:close>
    {#if assistant}<div class="assistant-delete-actions">
        {#if onDelete}<button
            class="secondary danger-text"
            type="button"
            onclick={() => onDelete?.(assistant)}>Delete assistant, keep chats</button
          >{/if}
        {#if onDeleteWithConversations}<button
            class="secondary danger-text"
            type="button"
            onclick={() => onDeleteWithConversations?.(assistant)}
            >Delete assistant and chats</button
          >{/if}
      </div>{/if}<button class="secondary" type="button" onclick={close}>Cancel</button><button
      class="primary"
      type="button"
      disabled={saving || !name.trim() || !modelId}
      onclick={submit}>{saving ? 'Saving…' : 'Save assistant'}</button
    >
  </div>
</Dialog>
