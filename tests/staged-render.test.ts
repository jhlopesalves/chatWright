import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/svelte';
import MarkdownContent from '../src/components/MarkdownContent.svelte';
import ChatMessage from '../src/components/ChatMessage.svelte';
import { renderBasicCitedMarkdown, renderCitedMarkdown } from '../src/lib/markdown';
import { webMessage, webSource, citation } from './web-fixtures';
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test('first final paint has safe Markdown, links, code copy and exact citations before enrichment', async () => {
  const source =
    String.raw`A cited equation \(x^2\) and [ordinary link](https://example.org).` +
    '\n\n```python\nprint("<script>literal</script>")\n```\n<script>bad()</script><img src=x onerror=bad()>';
  const callbacks: IdleRequestCallback[] = [];
  vi.stubGlobal('requestIdleCallback', (callback: IdleRequestCallback) => {
    callbacks.push(callback);
    return callbacks.length;
  });
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    callback(0);
    return 1;
  });
  const view = render(MarkdownContent, {
    content: source,
    citations: [citation(source.slice(0, source.indexOf('\n\n')))],
    sources: [webSource],
  });
  const root = document.querySelector('.markdown') as HTMLElement;
  expect(root.querySelector('p a:not(.web-citation)')?.getAttribute('href')).toBe(
    'https://example.org',
  );
  expect(root.querySelector('.web-citation')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Copy code block' })).toBeTruthy();
  expect(root.querySelector('script,[onerror],.katex,.hljs-built_in')).toBeNull();
  expect(root.dataset.renderStage).toBe('basic');
  expect(callbacks.length).toBeGreaterThan(0);
  // Even a deadline reached under continuous browser activity makes progress.
  while (callbacks.length) callbacks.shift()!({ didTimeout: true, timeRemaining: () => 0 });
  expect(root.dataset.renderStage).toBe('enhanced');
  expect(root.querySelector('.katex')).toBeTruthy();
  expect(root.querySelector('.hljs-built_in')).toBeTruthy();
  expect(root.querySelectorAll('.web-citation')).toHaveLength(1);
  expect(root.querySelector('script,[onerror]')).toBeNull();
  view.unmount();
});
test('basic and enhanced parsers have identical citation placement and omission semantics', () => {
  const source = String.raw`The estimate is \(\hat\beta\), under these assumptions.`;
  for (const endIndex of [Array.from(source).length, source.indexOf('beta') + 2, 10000]) {
    const citations = [{ ...citation(source), endIndex }];
    const basic = renderBasicCitedMarkdown(source, citations, [webSource]);
    const enhanced = renderCitedMarkdown(source, citations, [webSource]);
    expect(basic.omitted).toBe(enhanced.omitted);
    const parse = (html: string) => new DOMParser().parseFromString(html, 'text/html');
    expect(
      [...parse(basic.html).querySelectorAll('.web-citation')].map((e) => e.outerHTML),
    ).toEqual([...parse(enhanced.html).querySelectorAll('.web-citation')].map((e) => e.outerHTML));
  }
});
test('cancelled enhancement jobs cannot touch a replacement stream or unmounted content', async () => {
  const callbacks: IdleRequestCallback[] = [];
  vi.stubGlobal('requestIdleCallback', (callback: IdleRequestCallback) => {
    callbacks.push(callback);
    return callbacks.length;
  });
  const view = render(MarkdownContent, { content: '```python\nprint(42)\n```' });
  await view.rerender({ content: 'New incomplete response', streaming: true });
  while (callbacks.length) callbacks.shift()!({ didTimeout: true, timeRemaining: () => 0 });
  expect(document.querySelector('.markdown')?.textContent).toBe('New incomplete response\n');
  expect(document.querySelector('.hljs-built_in')).toBeNull();
  view.unmount();
});
test('ordinary footers hide all request accounting while details retain provenance and tokens', async () => {
  render(ChatMessage, { message: webMessage });
  expect(document.querySelector('.message-foot')?.textContent).not.toContain('reported');
  expect(document.querySelector('.message-foot')?.textContent).not.toContain(webMessage.modelId);
  expect(document.querySelector('.request-details')).toBeNull();
  expect(screen.queryByText(/ in · .* out/)).toBeNull();
  expect(screen.queryByText('Request cost details')).toBeNull();
  screen.getByRole('button', { name: 'Request details' }).click();
  await screen.findByRole('region', { name: 'Request details' });
  expect(document.querySelector('.request-details')?.textContent).toContain('reported');
  expect(document.querySelector('.request-details')?.textContent).toContain('in ·');
  screen.getByRole('button', { name: /Sources ·/ }).click();
  await waitFor(() => expect(document.querySelector('.message-sources')).toBeTruthy());
  expect(document.querySelector('.message-sources')?.textContent).not.toMatch(/cost|token|bill/i);
});
