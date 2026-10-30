<script lang="ts">
  import type { Model } from '../lib/types';
  import { providerName } from '../lib/types';
  import { inputDescription } from '../lib/attachments';
  import { modelPrices, tokenLimit } from '../lib/model-catalogue';
  export let model: Model;
</script>

<details class="picker-details">
  <summary>Model details · {model.name}</summary>
  <p>{providerName(model.providerId)} · <code>{model.id}</code></p>
  <p>
    {inputDescription(model)} · {tokenLimit(model.contextLength)} context · {tokenLimit(
      model.metadata?.maxOutputTokens,
    )} output limit
  </p>
  <p>{modelPrices(model).join(' · ') || 'Pricing unavailable'}</p>
  {#if model.reasoning?.supported_efforts?.length}<p>
      Reasoning: {model.reasoning.supported_efforts.join(' · ')}
    </p>{/if}
  <p>Supported parameters: {model.supportedParameters.join(', ') || 'Unverified'}</p>
  <p>
    {model.metadata?.provenance?.kind ?? 'Metadata source unverified'}{model.metadata?.provenance
      ?.verifiedAt
      ? ` · verified ${model.metadata.provenance.verifiedAt}`
      : ''} · fetched {new Date(model.fetchedAt).toLocaleString()}
  </p>
</details>
