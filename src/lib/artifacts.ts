import { marked, type Tokens } from 'marked';

export interface ArtifactSource {
  html: string;
  css: string;
  javascript: string;
}
export interface ArtifactCandidate {
  id: string;
  source: ArtifactSource;
}
export const ARTIFACT_CHANNEL = 'personal-chat-artifact-console';
export const MAX_CONSOLE_ENTRIES = 500;
export const MAX_CONSOLE_VALUE = 4000;
export const ARTIFACT_CSP = [
  "default-src 'none'",
  "script-src 'unsafe-inline'",
  "style-src 'unsafe-inline'",
  'img-src data: blob:',
  'font-src data:',
  'media-src data: blob:',
  "connect-src 'none'",
  "frame-src 'none'",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
].join('; ');

/** Use the same lexer as message rendering, including nested and tilde fences.
 * Multiple HTML documents deliberately have no inferred CSS/JS associations. */
export function artifactCandidates(markdown: string, messageId: string): ArtifactCandidate[] {
  const blocks: Tokens.Code[] = [];
  marked.walkTokens(marked.lexer(markdown), (token) => {
    if (token.type === 'code') blocks.push(token as Tokens.Code);
  });
  const language = (block: Tokens.Code) => block.lang?.trim().split(/\s+/)[0].toLowerCase();
  const html = blocks.filter((block) => ['html', 'htm'].includes(language(block) ?? ''));
  const combine = (languages: string[]) =>
    html.length === 1
      ? blocks
          .filter((block) => languages.includes(language(block) ?? ''))
          .map((b) => b.text)
          .join('\n\n')
      : '';
  return html.map((block, index) => ({
    id: `${messageId}:${index}`,
    source: { html: block.text, css: combine(['css']), javascript: combine(['js', 'javascript']) },
  }));
}

// This code is serialised into the opaque sandbox, never executed in the app.
// Traversal limits apply before serialisation, including circular objects,
// throwing getters and very large arrays. Rate limiting also bounds normal logs
// queued for the parent, not just the history retained by the UI.
const consoleBootstrap = String.raw`
(() => {
  const channel = 'personal-chat-artifact-console';
  const runId = document.currentScript.dataset.run;
  let period = Date.now(), count = 0;
  function describe(value, depth = 0, seen = new WeakSet()) {
    try {
      if (typeof value === 'string') return value.slice(0, 4000);
      if (value === null || typeof value !== 'object') return String(value).slice(0, 4000);
      if (seen.has(value)) return '[Circular]';
      if (depth >= 3) return '[Object]';
      seen.add(value);
      if (value instanceof Error) {
        // WebKit stacks can contain frames without the error name/message.
        const label = String(value.name) + ': ' + String(value.message);
        const stack = String(value.stack || '');
        return (stack.includes(label) ? stack : label + (stack ? '\n' + stack : '')).slice(0, 4000);
      }
      const keys = Object.keys(value).slice(0, 30);
      return (Array.isArray(value) ? '[' : '{') + keys.map(key => {
        let item;
        try { item = describe(value[key], depth + 1, seen); } catch { item = '[Unreadable]'; }
        return (Array.isArray(value) ? '' : key.slice(0, 100) + ': ') + item;
      }).join(', ').slice(0, 3900) + (Array.isArray(value) ? ']' : '}');
    } catch { return '[Unserialisable]'; }
  }
  function send(level, values) {
    const now = Date.now();
    if (now - period >= 1000) { period = now; count = 0; }
    if (++count > 100) return;
    try {
      parent.postMessage({ channel, type: 'console', runId, level,
        values: values.slice(0, 8).map(value => describe(value).slice(0, 4000)) }, '*');
    } catch { /* A log must never break the prototype. */ }
  }
  for (const level of ['log', 'info', 'warn', 'error']) {
    console[level] = (...values) => send(level, values);
  }
  addEventListener('error', event => send('error', [event.message || 'Runtime error',
    (event.filename || '') + ':' + event.lineno + ':' + event.colno]));
  addEventListener('unhandledrejection', event => send('error', ['Unhandled promise rejection', event.reason]));
  addEventListener('securitypolicyviolation', event => send('warn', [
    'Sandbox blocked ' + event.violatedDirective, event.blockedURI]));
})();`;

/** Build an inert document, then serialise it for a sandboxed Blob navigation.
 * No generated node is attached to the application's live DOM. CSP and the
 * console bridge precede every authored resource, including head scripts.
 *
 * Blob documents inherit the creator's CSP. Production therefore supplies a
 * Tauri-generated script nonce, allowing these inline scripts under that policy
 * without unsafe-inline/eval/blob script permission in the main document. The
 * Artifact's additional policy still forbids ALL external script sources, even
 * if generated code reads its nonce. */
export function buildArtifactDocument(source: ArtifactSource, runId: string, nonce = ''): string {
  const doc = new DOMParser().parseFromString(source.html, 'text/html');
  const policy = doc.createElement('meta');
  policy.httpEquiv = 'Content-Security-Policy';
  policy.content = ARTIFACT_CSP;
  const charset = doc.createElement('meta');
  charset.setAttribute('charset', 'utf-8');
  const bridge = doc.createElement('script');
  bridge.dataset.run = runId;
  bridge.textContent = consoleBootstrap;
  // A nonce on an external script would authorise that source under inherited
  // policies. Only inline scripts receive it; the Artifact CSP rejects imports.
  for (const script of Array.from(doc.querySelectorAll('script'))) {
    if (!Array.from(script.attributes).some((attr) => ['src', 'href'].includes(attr.localName)))
      script.setAttribute('nonce', nonce);
  }
  bridge.setAttribute('nonce', nonce);
  doc.head.prepend(charset, policy, bridge);
  if (source.css) {
    const style = doc.createElement('style');
    style.textContent = source.css.replace(/<\/style/gi, '<\\/style');
    doc.head.append(style);
  }
  // Inline event attributes cannot carry a CSP nonce. Compile their authored
  // function bodies into ordinary, nonce-bearing sandbox scripts, preserving
  // `this`, `event` and return-false behaviour without eval or Function().
  const marker = 'data-personal-chat-handler';
  for (const element of Array.from(doc.querySelectorAll(`[${marker}]`)))
    element.removeAttribute(marker);
  let handlerIndex = 0;
  for (const element of Array.from(doc.querySelectorAll('*'))) {
    const handlers = Array.from(element.attributes).filter(
      (attr) => attr.name.toLowerCase().startsWith('on') && attr.name.toLowerCase() in element,
    );
    if (!handlers.length) continue;
    const id = String(handlerIndex++);
    element.setAttribute(marker, id);
    const assignments = handlers
      .map((attr) => {
        const name = attr.name.toLowerCase();
        element.removeAttribute(attr.name);
        // Body load handlers conventionally belong to the window.
        const target = element.tagName === 'BODY' && name in window ? 'window' : 'target';
        return `${target}[${JSON.stringify(name)}] = function(event) {\n${attr.value}\n};`;
      })
      .join('\n');
    const script = doc.createElement('script');
    script.setAttribute('nonce', nonce);
    script.textContent = `(() => { const target = document.querySelector('[${marker}="${id}"]');
      if (!target) return;
      ${assignments}
      target.removeAttribute('${marker}');
    })();`.replace(/<\/script/gi, '<\\/script');
    doc.body.append(script);
  }
  if (source.javascript) {
    const script = doc.createElement('script');
    script.setAttribute('nonce', nonce);
    script.textContent = source.javascript.replace(/<\/script/gi, '<\\/script');
    doc.body.append(script);
  }
  return '<!doctype html>\n' + doc.documentElement.outerHTML;
}

export interface ArtifactConsoleEntry {
  level: 'log' | 'info' | 'warn' | 'error';
  values: string[];
  timestamp: number;
}

/** Frame identity is mandatory: opaque origins all report origin "null". */
export function artifactConsoleEntry(
  event: MessageEvent,
  frame: Window | null,
  runId: string,
): ArtifactConsoleEntry | null {
  if (!frame || event.source !== frame) return null;
  const data = event.data;
  if (
    !data ||
    typeof data !== 'object' ||
    data.channel !== ARTIFACT_CHANNEL ||
    data.type !== 'console' ||
    data.runId !== runId ||
    !['log', 'info', 'warn', 'error'].includes(data.level) ||
    !Array.isArray(data.values) ||
    data.values.length > 8 ||
    !data.values.every(
      (value: unknown) => typeof value === 'string' && value.length <= MAX_CONSOLE_VALUE,
    )
  )
    return null;
  return { level: data.level, values: data.values, timestamp: Date.now() };
}
