<script lang="ts">
  import ModelPicker from '../src/components/ModelPicker.svelte';
  import type { Model, ProviderId } from '../src/lib/types';
  export let models: Model[];
  export let onSelection: (providerId: ProviderId, modelId: string) => void;
  let providerId: ProviderId = 'openai';
  let modelId = 'gpt-6.1-sol';
</script>

<ModelPicker
  {models}
  {providerId}
  {modelId}
  onSelect={(provider, id) => {
    providerId = provider;
    modelId = id;
    onSelection(provider, id);
  }}
/>
