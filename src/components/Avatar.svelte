<script lang="ts">
  export let value: string;
  export let fallback: string;
  export let large = false;
</script>

<span class:large class="avatar"
  >{#if value.startsWith('data:image/')}<img src={value} alt="" />{:else}{value ||
      fallback.slice(0, 1).toUpperCase()}{/if}</span
>
