import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import ArtifactPanel from '../src/components/ArtifactPanel.svelte';
import { api } from '../src/lib/api';
import ChatMessage from '../src/components/ChatMessage.svelte';
import {
  ARTIFACT_CHANNEL,
  ARTIFACT_CSP,
  artifactCandidates,
  artifactConsoleEntry,
  buildArtifactDocument,
  MAX_CONSOLE_ENTRIES,
} from '../src/lib/artifacts';
import { webMessage } from './web-fixtures';
import { artifactQaMessages, kmeansCss, kmeansHtml, kmeansJs } from './artifact-fixtures';

const fence = (lang: string, text: string) => `\`\`\`${lang}\n${text}\n\`\`\``;
const source = {
  html: '<h1>Original</h1>',
  css: 'h1 { color: red }',
  javascript: 'console.log("ready")',
};
const candidate = { id: 'message:0', source };
beforeEach(() => {
  vi.spyOn(api, 'artifactExecutionAvailable').mockResolvedValue(true);
  let sequence = 0;
  URL.createObjectURL = vi.fn(() => `blob:artifact-${++sequence}`);
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

test('native Android policy fails closed before and after its asynchronous check', async () => {
  let resolve!: (available: boolean) => void;
  vi.mocked(api.artifactExecutionAvailable).mockReturnValueOnce(
    new Promise((done) => {
      resolve = done;
    }),
  );
  render(ArtifactPanel, { artifact: candidate, onClose: vi.fn() });
  const run = screen.getByRole('button', { name: 'Run', exact: true });
  expect(run).toHaveProperty('disabled', true);
  await fireEvent.click(run);
  expect(URL.createObjectURL).not.toHaveBeenCalled();
  resolve(false);
  expect(await screen.findByText(/native bridge cannot be isolated/)).toBeTruthy();
  await fireEvent.click(run);
  expect(URL.createObjectURL).not.toHaveBeenCalled();
  expect(screen.queryByTitle('Artifact preview')).toBeNull();
  await userEvent.click(screen.getByRole('tab', { name: 'Code', exact: true }));
  const editor = screen.getByRole('textbox', { name: 'Artifact HTML source' });
  await fireEvent.input(editor, { target: { value: '<h1>Edited source only</h1>' } });
  expect(editor).toHaveProperty('value', '<h1>Edited source only</h1>');
  expect(run).toHaveProperty('disabled', true);
});

test('a failed native policy check never enables Artifact execution', async () => {
  vi.mocked(api.artifactExecutionAvailable).mockRejectedValueOnce(new Error('IPC failed'));
  render(ArtifactPanel, { artifact: candidate, onClose: vi.fn() });
  expect(await screen.findByRole('alert')).toHaveProperty(
    'textContent',
    expect.stringContaining('Could not verify Artifact isolation'),
  );
  expect(screen.getByRole('button', { name: 'Run', exact: true })).toHaveProperty('disabled', true);
  expect(URL.createObjectURL).not.toHaveBeenCalled();
});

test('lexer combines exactly one HTML block and preserves CSS/JS order and language aliases', () => {
  const markdown = [
    fence('css', 'first'),
    fence('HTML title', '<main>ok</main>'),
    fence('js', 'one'),
    fence('css', 'second'),
    fence('javascript', 'two'),
  ].join('\n\n');
  expect(artifactCandidates(markdown, 'm')).toEqual([
    {
      id: 'm:0',
      source: {
        html: '<main>ok</main>',
        css: 'first\n\nsecond',
        javascript: 'one\n\ntwo',
      },
    },
  ]);
  expect(artifactCandidates(fence('htm', 'fragment'), 'm')[0].source.html).toBe('fragment');
});
test('separate HTML candidates have no ambiguous CSS/JS associations', () => {
  const blocks = artifactCandidates(
    [fence('html', 'one'), fence('css', 'style'), fence('htm', 'two'), fence('js', 'script')].join(
      '\n\n',
    ),
    'm',
  );
  expect(blocks.map((b) => b.source)).toEqual([
    { html: 'one', css: '', javascript: '' },
    { html: 'two', css: '', javascript: '' },
  ]);
});
// The Visual-mode authoring contract (RequestPolicy) mirrors these two rules:
// one Artifact = one HTML fence + optional CSS/JS fences; several Artifacts =
// each HTML document carries its own inline CSS/JS. The parser never guesses
// which document owns a shared fence, so the model is told not to emit one.
test('fence contract: authored single-Artifact fixture associates its CSS and JS fences', () => {
  const [kmeans] = artifactCandidates(artifactQaMessages.kmeans, 'k');
  expect(artifactCandidates(artifactQaMessages.kmeans, 'k')).toHaveLength(1);
  expect(kmeans.source).toEqual({
    html: kmeansHtml.trim(),
    css: kmeansCss.trim(),
    javascript: kmeansJs.trim(),
  });
});
test('fence contract: multiple self-contained HTML documents keep only their inline resources', () => {
  const documents = artifactCandidates(artifactQaMessages.inline, 'i');
  expect(documents.map((d) => d.id)).toEqual(['i:0', 'i:1']);
  for (const artifact of documents) {
    expect(artifact.source.css).toBe('');
    expect(artifact.source.javascript).toBe('');
    expect(artifact.source.html).toMatch(/<style>[\s\S]*<script>/);
  }
});
test('offline contract: inline CSS, JS and animation survive; network stays forbidden', () => {
  const built = buildArtifactDocument(
    artifactCandidates(artifactQaMessages.inline, 'i')[0].source,
    'run',
    'nonce',
  );
  const doc = new DOMParser().parseFromString(built, 'text/html');
  const styles = Array.from(doc.querySelectorAll('style'), (s) => s.textContent).join('\n');
  expect(styles).toContain('transition: transform 600ms');
  expect(styles).toContain('@keyframes fade');
  const inline = Array.from(doc.querySelectorAll('script:not([src])'));
  expect(inline.every((s) => s.getAttribute('nonce') === 'nonce')).toBe(true);
  expect(inline.some((s) => s.textContent?.includes('requestAnimationFrame'))).toBe(true);
  // Remote resources are left inert for the CSP to refuse; none gains a nonce.
  expect(doc.querySelector('script[src]')?.hasAttribute('nonce')).toBe(false);
  // Personal Chat injects no generic motion into authored content.
  expect(built).not.toMatch(/transition:\s*all/);
  for (const directive of [
    "default-src 'none'",
    "connect-src 'none'",
    "frame-src 'none'",
    "object-src 'none'",
    "form-action 'none'",
    'font-src data:',
    'img-src data: blob:',
  ])
    expect(ARTIFACT_CSP).toContain(directive);
  expect(ARTIFACT_CSP).not.toMatch(/https?:|wss?:|\*|'self'|allow-same-origin/);
  // The authored motion fixture must itself be offline.
  // (The SVG namespace URI is an identifier, not a resource load.)
  expect(artifactQaMessages.kmeans).not.toMatch(
    /(src|href)\s*=\s*["']?https?:|url\(\s*["']?https?:|@import|^\s*import\s|\bfetch\(|XMLHttpRequest|WebSocket/m,
  );
});
test.each(['css', 'js', 'javascript', 'python', 'bash', 'rust', 'sql', ''])(
  '%s without HTML is never executable',
  (lang) => {
    expect(artifactCandidates(fence(lang, 'content'), 'm')).toEqual([]);
  },
);
test('lexer respects longer fences, tilde fences, nested blockquotes and literal fences within code', () => {
  expect(artifactCandidates('````html\n<p>```</p>\n````', 'm')[0].source.html).toBe('<p>```</p>');
  expect(artifactCandidates('> ~~~htm\n> <b>nested</b>\n> ~~~', 'm')[0].source.html).toBe(
    '<b>nested</b>',
  );
  expect(artifactCandidates(fence('markdown', '~~~html\nignored\n~~~'), 'm')).toEqual([]);
});

test.each([
  '<main>fragment</main>',
  '<!doctype html><html lang="pt"><head><title>Complete</title><style>body{margin:0}</style><script>console.log("head")</script></head><body><main>complete</main></body></html>',
  '<html><head></head><body><div><table><p>malformed',
])(
  'document builder wraps/preserves HTML inertly and puts policy/bridge before authored code',
  (html) => {
    const result = buildArtifactDocument({ ...source, html }, 'run', 'inherited-nonce');
    const doc = new DOMParser().parseFromString(result, 'text/html');
    expect(result.startsWith('<!doctype html>')).toBe(true);
    expect(doc.head.children[1].getAttribute('content')).toBe(ARTIFACT_CSP);
    const bridge = doc.querySelector('script')!;
    expect(bridge.textContent).toContain('unhandledrejection');
    expect(bridge.textContent).toContain('securitypolicyviolation');
    expect(bridge.getAttribute('data-run')).toBe('run');
    expect(bridge.getAttribute('nonce')).toBe('inherited-nonce');
    expect(doc.body.lastElementChild?.textContent).toBe(source.javascript);
    expect(doc.head.lastElementChild?.textContent).toBe(source.css);
    expect(doc.querySelectorAll('html')).toHaveLength(1);
    if (html.includes('lang=')) expect(doc.documentElement.lang).toBe('pt');
    expect(document.querySelector('main')).toBeNull();
  },
);
test('CSP never permits network, eval, frames or external scripts, even when nonces are known', () => {
  const result = buildArtifactDocument(
    {
      html: '<script src="https://example.com/x.js"></script><script>const x=1</script>',
      css: '/* </style><script>bad</script> */',
      javascript: 'console.log("</script>")',
    },
    'run',
    'nonce',
  );
  const doc = new DOMParser().parseFromString(result, 'text/html');
  expect(doc.querySelector('script[src]')?.getAttribute('nonce')).toBeNull();
  expect(doc.querySelectorAll('script')).toHaveLength(4);
  expect(ARTIFACT_CSP).toContain("connect-src 'none'");
  expect(ARTIFACT_CSP).toContain("frame-src 'none'");
  expect(ARTIFACT_CSP).not.toMatch(/https?:|unsafe-eval|nonce-|\*/);
});

function consoleEvent(frame: Window | null, data: unknown) {
  return new MessageEvent('message', { source: frame, data });
}
const log = (runId = 'run') => ({
  channel: ARTIFACT_CHANNEL,
  type: 'console',
  runId,
  level: 'log',
  values: ['hello'],
});
test('bridge validates active frame identity, run ID and bounded payload structure', () => {
  const frame = document.createElement('iframe');
  document.body.append(frame);
  const win = frame.contentWindow;
  expect(artifactConsoleEntry(consoleEvent(win, log()), win, 'run')?.values).toEqual(['hello']);
  for (const data of [
    null,
    'text',
    {},
    { ...log(), values: [1] },
    { ...log(), values: ['x'.repeat(4001)] },
    { ...log(), values: Array(9).fill('x') },
    { ...log(), level: 'unknown' },
    log('stale'),
  ]) {
    expect(artifactConsoleEntry(consoleEvent(win, data), win, 'run')).toBeNull();
  }
  expect(artifactConsoleEntry(consoleEvent(window, log()), win, 'run')).toBeNull();
  expect(artifactConsoleEntry(consoleEvent(null, log()), null, 'run')).toBeNull();
  frame.remove();
});

test('opening and editing are inert; Run executes current source, Reset releases preview and requires Run', async () => {
  const user = userEvent.setup();
  const view = render(ArtifactPanel, { artifact: candidate, onClose: vi.fn() });
  expect(URL.createObjectURL).not.toHaveBeenCalled();
  expect(screen.queryByTitle('Artifact preview')).toBeNull();
  await user.click(screen.getByRole('tab', { name: 'Code', exact: true }));
  for (const label of ['HTML', 'CSS', 'JavaScript']) {
    await user.click(screen.getByRole('button', { name: label, exact: true }));
    await user.clear(screen.getByRole('textbox', { name: `Artifact ${label} source` }));
    await user.type(
      screen.getByRole('textbox', { name: `Artifact ${label} source` }),
      `edited ${label}`,
    );
  }
  expect(URL.createObjectURL).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button', { name: 'Run', exact: true }));
  const iframe = screen.getByTitle('Artifact preview');
  expect(iframe.getAttribute('sandbox')).toBe('allow-scripts');
  expect(URL.createObjectURL).toHaveBeenCalledOnce();
  await user.click(screen.getByRole('button', { name: 'Run', exact: true }));
  expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:artifact-1');
  expect(screen.getByTitle('Artifact preview')).not.toBe(iframe);
  await user.click(screen.getByRole('button', { name: 'Reset', exact: true }));
  expect(screen.queryByTitle('Artifact preview')).toBeNull();
  expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:artifact-2');
  expect(URL.createObjectURL).toHaveBeenCalledTimes(2);
  for (const [label, text] of [
    ['HTML', source.html],
    ['CSS', source.css],
    ['JavaScript', source.javascript],
  ]) {
    await user.click(screen.getByRole('button', { name: label, exact: true }));
    expect(screen.getByRole('textbox', { name: `Artifact ${label} source` })).toHaveProperty(
      'value',
      text,
    );
  }
  await user.click(screen.getByRole('button', { name: 'Run', exact: true }));
  view.unmount();
  expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:artifact-3');
});
test('switching Artifact props releases previous preview and leaves the new source inert', async () => {
  const view = render(ArtifactPanel, { artifact: candidate, onClose: vi.fn() });
  await userEvent.click(screen.getByRole('button', { name: 'Run', exact: true }));
  await view.rerender({ artifact: { id: 'other', source: { ...source, html: '<h1>Other</h1>' } } });
  expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:artifact-1');
  expect(screen.queryByTitle('Artifact preview')).toBeNull();
  expect(URL.createObjectURL).toHaveBeenCalledOnce();
});
test('console only accepts active iframe messages, caps retained entries, clears and clears on Run', async () => {
  const blobs: Blob[] = [];
  vi.mocked(URL.createObjectURL).mockImplementation((blob) => {
    blobs.push(blob as Blob);
    return `blob:${blobs.length}`;
  });
  // Blob.text is absent from jsdom, so inspect the builder's run identity from
  // the panel's UUID instead of introducing a second document construction path.
  vi.spyOn(crypto, 'randomUUID').mockReturnValue('00000000-0000-4000-8000-000000000001');
  render(ArtifactPanel, { artifact: candidate, onClose: vi.fn() });
  await userEvent.click(screen.getByRole('button', { name: 'Run', exact: true }));
  await waitFor(() => expect(blobs).toHaveLength(1));
  const frame = (screen.getByTitle('Artifact preview') as HTMLIFrameElement).contentWindow;
  const data = log('00000000-0000-4000-8000-000000000001');
  window.dispatchEvent(consoleEvent(window, data));
  window.dispatchEvent(consoleEvent(frame, { ...data, values: [null] }));
  await userEvent.click(screen.getByRole('tab', { name: 'Console' }));
  expect(screen.getByText('No console output.')).toBeTruthy();
  for (let i = 0; i < 510; i++)
    window.dispatchEvent(consoleEvent(frame, { ...data, values: [String(i)] }));
  await waitFor(() =>
    expect(screen.getByLabelText('Artifact console entries').children).toHaveLength(
      MAX_CONSOLE_ENTRIES,
    ),
  );
  expect(screen.getByLabelText('Artifact console entries').children[0].textContent).toContain('10');
  await userEvent.click(screen.getByRole('button', { name: 'Clear', exact: true }));
  expect(screen.getByText('No console output.')).toBeTruthy();
  window.dispatchEvent(consoleEvent(frame, data));
  await userEvent.click(screen.getByRole('button', { name: 'Run', exact: true }));
  expect(screen.getByText('No console output.')).toBeTruthy();
  vi.restoreAllMocks();
});
test('construction failure is local and Run remains recoverable', async () => {
  vi.mocked(URL.createObjectURL).mockImplementationOnce(() => {
    throw new Error('Blob unavailable');
  });
  render(ArtifactPanel, { artifact: candidate, onClose: vi.fn() });
  await userEvent.click(screen.getByRole('button', { name: 'Run', exact: true }));
  expect(await screen.findByRole('alert')).toHaveProperty(
    'textContent',
    expect.stringContaining('Blob unavailable'),
  );
  await userEvent.click(screen.getByRole('button', { name: 'Run', exact: true }));
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.getByTitle('Artifact preview')).toBeTruthy();
});
test('tabs support arrow keys, close is accessible and only assistant HTML has an action', async () => {
  const onClose = vi.fn();
  const view = render(ArtifactPanel, { artifact: candidate, onClose, overlay: true });
  await fireEvent.keyDown(screen.getByRole('tab', { name: 'Preview', exact: true }), {
    key: 'ArrowRight',
  });
  await waitFor(() =>
    expect(document.activeElement).toBe(screen.getByRole('tab', { name: 'Code', exact: true })),
  );
  expect(screen.getByRole('tab', { name: 'Code', exact: true }).getAttribute('aria-selected')).toBe(
    'true',
  );
  await userEvent.click(screen.getByRole('button', { name: 'Close Artifact' }));
  expect(onClose).toHaveBeenCalledOnce();
  view.unmount();
  const onArtifact = vi.fn();
  const message = render(ChatMessage, {
    message: { ...webMessage, content: fence('html', '<h1>x</h1>') },
    onArtifact,
  });
  await userEvent.click(screen.getByRole('button', { name: 'Open Artifact', exact: true }));
  expect(onArtifact).toHaveBeenCalledWith(
    expect.objectContaining({ source: { html: '<h1>x</h1>', css: '', javascript: '' } }),
    expect.any(HTMLButtonElement),
  );
  await message.rerender({
    message: { ...webMessage, role: 'user', content: fence('html', '<h1>x</h1>') },
  });
  expect(screen.queryByRole('button', { name: 'Open Artifact', exact: true })).toBeNull();
});

test('inline event handlers become nonce-bearing sandbox functions without eval', () => {
  const result = buildArtifactDocument(
    {
      html: '<button onclick="console.log(this.id); return false" id="counter">Count</button>',
      css: '',
      javascript: '',
    },
    'run',
    'nonce',
  );
  const doc = new DOMParser().parseFromString(result, 'text/html');
  expect(doc.querySelector('button')?.hasAttribute('onclick')).toBe(false);
  const handler = doc.body.querySelector('script')!;
  expect(handler.getAttribute('nonce')).toBe('nonce');
  expect(handler.textContent).toContain('function(event)');
  expect(handler.textContent).toContain('console.log(this.id); return false');
  expect(handler.textContent).not.toMatch(/eval\(|new Function/);
});
