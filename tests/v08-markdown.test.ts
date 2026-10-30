import { afterEach, expect, test } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/svelte';
import {
  renderMarkdown,
  renderStreamingMarkdown,
  renderCitedMarkdown,
  renderBasicCitedMarkdown,
} from '../src/lib/markdown';
import ChatMessage from '../src/components/ChatMessage.svelte';
import { webMessage, webSource, citation } from './web-fixtures';
afterEach(cleanup);
const doc = (source: string) =>
  new DOMParser().parseFromString(renderMarkdown(source), 'text/html');
test.each([
  [String.raw`Inline \(x^2 + y^2\).`, 1],
  [String.raw`\[\sum_{i=1}^{n} x_i\]`, 1],
  [String.raw`\(x\), \(y\), \[z^2\]`, 3],
  ['$x^2$ and $$x+y$$', 2],
  [
    String.raw`- First \(\alpha\)
- Second **bold** \(\beta\)`,
    2,
  ],
])('math fixture %# renders with accessible MathML', (source, count) => {
  const result = doc(source);
  expect(result.querySelectorAll('.katex')).toHaveLength(count);
  expect(result.querySelectorAll('math')).toHaveLength(count);
  expect(result.querySelectorAll('[data-math-source]')).toHaveLength(count);
});
test.each([
  'Costs $5 and $10.50 per day; $20 tomorrow.',
  String.raw`Escaped \$x\$ and \$5.`,
  '`\\(x\\)` and ```not an equation```',
  '```latex\n\\[x^2\\]\n```',
  '$5$ is a price; $10 and $20 are amounts.',
])('currency, escaped dollars and code fixture %# stay literal', (source) =>
  expect(doc(source).querySelector('.katex')).toBeNull(),
);
test('malformed math preserves source; untrusted commands do not create links or images', () => {
  expect(doc(String.raw`\(\frac{\)`).querySelector('.math-error')?.textContent).toBe(
    String.raw`\(\frac{\)`,
  );
  const hostile = doc(
    String.raw`\(\href{javascript:alert(1)}{x}\) \(\includegraphics{https://example.org/pixel.png}\) <script>alert(1)</script><img src=x onerror=alert(1)>`,
  );
  expect(
    hostile.querySelector('script, [onerror], a[href^="javascript:"], img[src^="https:"]'),
  ).toBeNull();
});
test('a cited passage may contain maths without splitting its source', () => {
  const source = String.raw`The estimate is \(\hat\beta\), under these assumptions.`;
  const result = renderCitedMarkdown(source, [citation(source)], [webSource]);
  const rendered = new DOMParser().parseFromString(result.html, 'text/html');
  expect(result.omitted).toBe(0);
  expect(rendered.querySelectorAll('.katex')).toHaveLength(1);
  expect(rendered.querySelectorAll('.web-citation')).toHaveLength(1);
  expect(rendered.querySelector('.math-equation .web-citation')).toBeNull();

  const insideEquation = source.indexOf('beta') + 2;
  const unsafe = renderCitedMarkdown(
    source,
    [{ ...citation(source), endIndex: insideEquation }],
    [webSource],
  );
  expect(unsafe.omitted).toBe(1);
  expect(unsafe.html).not.toContain('web-citation');
});
test('streaming defers code highlighting, maths and citations while sanitising incomplete fences', () => {
  const source = '```python\n' + 'print("<script>unsafe</script>")\n'.repeat(1000);
  const result = new DOMParser().parseFromString(renderStreamingMarkdown(source), 'text/html');
  expect(result.querySelectorAll('code')).toHaveLength(1);
  expect(result.querySelector('script, .hljs-keyword, .katex')).toBeNull();
  expect(doc(`${source}\n\`\`\``).querySelector('.hljs-built_in')).toBeTruthy();
});
test('user Markdown supports lists, tables, code and math without interpreting file contents', async () => {
  render(ChatMessage, {
    message: {
      ...webMessage,
      role: 'user',
      web: null,
      attachments: [],
      content:
        String.raw`A prompt \(x^2\)

- one
- two

| a | b |
| - | - |
| 1 | 2 |

` + '```python\nprint(42)\n```\n<script>bad()</script>',
    },
  });
  expect(document.querySelector('.message.user .markdown ul')).toBeTruthy();
  expect(document.querySelector('.message.user table')).toBeTruthy();
  await waitFor(() => expect(document.querySelector('.message.user .katex')).toBeTruthy());
  expect(document.querySelector('script')).toBeNull();
  expect(screen.getByRole('button', { name: 'Copy code block' })).toBeTruthy();
});

test('long-response render timings are recorded without machine-specific thresholds', () => {
  const source = Array.from(
    { length: 120 },
    (_, i) =>
      `Section ${i}\n\n` +
      '```python\n' +
      'print("technical fixture")\n'.repeat(8) +
      '```\n\n' +
      String.raw`\[\hat\beta=(X^TX)^{-1}X^Ty\]`,
  ).join('\n\n');
  const measure = (renderer: (text: string) => string) => {
    const times = [];
    for (let i = 0; i < 5; i++) {
      const start = performance.now();
      renderer(source);
      times.push(performance.now() - start);
    }
    return times.sort((a, b) => a - b)[2];
  };
  const final = measure(renderMarkdown),
    streaming = measure(renderStreamingMarkdown),
    basic = measure((text) => renderBasicCitedMarkdown(text).html);
  console.info(
    `render fixture ${source.length} characters: final median ${final.toFixed(1)}ms; streaming median ${streaming.toFixed(1)}ms; basic final median ${basic.toFixed(1)}ms`,
  );
  expect(renderStreamingMarkdown(source)).not.toContain('hljs-built_in');
}, 30_000);
