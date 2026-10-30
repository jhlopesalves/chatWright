<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { renderBasicCitedMarkdown, renderStreamingMarkdown, renderCode } from '../lib/markdown';
  import { enhanceRendered } from '../lib/render-enhancements';
  import { safeWebUrl } from '../lib/web';
  import type { Citation, WebSource } from '../lib/types';
  export let content: string;
  export let citations: Citation[] = [];
  export let sources: WebSource[] = [];
  export let streaming = false;
  export let codeLanguage: string | null = null;
  let error = '';
  let copyStatus = '';
  $: rendered =
    codeLanguage !== null
      ? { html: renderCode(content, codeLanguage), omitted: 0 }
      : streaming
        ? { html: renderStreamingMarkdown(content), omitted: 0 }
        : renderBasicCitedMarkdown(content, citations, sources);
  async function click(event: MouseEvent) {
    const target = event.target as HTMLElement;
    const button = target.closest<HTMLButtonElement>('.code-copy');
    if (button) {
      try {
        await navigator.clipboard.writeText(
          button.closest('.code-block')?.querySelector('code')?.textContent ?? '',
        );
        copyStatus = 'Code copied';
        button.textContent = 'Copied';
        setTimeout(() => {
          if (button.isConnected) button.textContent = 'Copy';
        }, 1500);
      } catch (e) {
        error = `Could not copy code: ${String(e)}`;
      }
      return;
    }
    const anchor = target.closest<HTMLAnchorElement>('a[href]');
    if (!anchor) return;
    event.preventDefault();
    const href = anchor.getAttribute('href') ?? '';
    try {
      const url = new URL(href);
      if (anchor.dataset.webCitation && !safeWebUrl(href)) return;
      if (!['https:', 'http:', 'mailto:'].includes(url.protocol)) return;
      await openUrl(url.href);
      error = '';
    } catch (e) {
      error = `Could not open link: ${String(e)}`;
    }
  }
</script>

<div
  class="markdown"
  onclick={click}
  role="presentation"
  use:enhanceRendered={{ html: rendered.html, streaming }}
>
  {@html rendered.html}
</div>
{#if rendered.omitted > 0}<p class="hint citation-warning">
    The answer was preserved, but {rendered.omitted === 1
      ? 'one citation could'
      : `${rendered.omitted} citations could`} not be displayed safely. Available source links remain
    in Sources.
  </p>{/if}
{#if error}<p class="error small" role="alert">{error}</p>{/if}
<span class="sr-only" role="status">{copyStatus}</span>
