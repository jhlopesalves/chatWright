<script lang="ts">
  import Icon from './Icon.svelte';
  import type { Model, WebMode } from '../lib/types';
  import { supportsWeb } from '../lib/web';
  export let mode: WebMode = 'off';
  export let model: Model | undefined;
  export let disabled = false;
  export let onChange: (mode: WebMode) => void;
  $: available = supportsWeb(model);
</script>

<button
  class="secondary web-control"
  class:web-auto={mode === 'auto'}
  type="button"
  aria-pressed={mode === 'auto'}
  disabled={disabled || (!available && mode === 'off')}
  title={available
    ? 'The model may search the live web when useful.'
    : 'Web unavailable for this model/route. Choose a model with verified web-tool support.'}
  onclick={() => onChange(mode === 'auto' ? 'off' : 'auto')}
  ><Icon name="globe" />Web: {mode === 'auto' ? 'Auto' : 'Off'}</button
>
