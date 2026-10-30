import katex from 'katex';
import { marked, Marked, type Token, type Tokens } from 'marked';
import type { Citation, WebSource } from './types';
import { displaySources } from './web';
import DOMPurify from 'dompurify';
import hljs from 'highlight.js/lib/core';
import javascript from 'highlight.js/lib/languages/javascript';
import typescript from 'highlight.js/lib/languages/typescript';
import python from 'highlight.js/lib/languages/python';
import rust from 'highlight.js/lib/languages/rust';
import sql from 'highlight.js/lib/languages/sql';
import bash from 'highlight.js/lib/languages/bash';
import json from 'highlight.js/lib/languages/json';
import xml from 'highlight.js/lib/languages/xml';
import css from 'highlight.js/lib/languages/css';
import markdown from 'highlight.js/lib/languages/markdown';
import r from 'highlight.js/lib/languages/r';
import yaml from 'highlight.js/lib/languages/yaml';
import ini from 'highlight.js/lib/languages/ini';

for (const [name, language] of Object.entries({
  javascript,
  typescript,
  python,
  rust,
  sql,
  bash,
  json,
  xml,
  css,
  markdown,
  r,
  yaml,
  toml: ini,
}))
  hljs.registerLanguage(name, language);
for (const [language, aliases] of Object.entries({
  python: ['py'],
  javascript: ['js'],
  typescript: ['ts'],
  bash: ['sh', 'shell', 'zsh'],
  xml: ['html'],
  yaml: ['yml'],
}))
  hljs.registerAliases(aliases, { languageName: language });

const escape = (value: string) =>
  value.replace(
    /[&<>"']/g,
    (character) =>
      ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[character]!,
  );

const renderer = new marked.Renderer();
function codeHtml({ text, lang }: Tokens.Code, enhance: boolean) {
  const language = lang?.trim().split(/\s+/)[0] ?? '';
  const highlighted =
    enhance && language && hljs.getLanguage(language)
      ? hljs.highlight(text, { language, ignoreIllegals: true }).value
      : escape(text);
  return `<figure class="code-block"><figcaption><span>${escape(language || 'Code')}</span><button type="button" class="code-copy" aria-label="Copy code block">Copy</button></figcaption><pre><code data-code-language="${escape(language)}" class="${enhance ? 'hljs' : ''}">${highlighted}</code></pre></figure>`;
}
renderer.code = (token: Tokens.Code) => codeHtml(token, true);

function mathHtml(source: string, displayMode: boolean, raw: string): string {
  try {
    return katex.renderToString(source, {
      displayMode,
      output: 'htmlAndMathml',
      trust: false,
      strict: 'ignore',
      throwOnError: true,
      maxExpand: 1000,
      maxSize: 20,
    });
  } catch {
    return `<span class="math-error" title="Could not render equation; original source preserved">${escape(raw)}</span>`;
  }
}

/** Math is tokenised before Markdown consumes backslash escapes. Code tokens
 * retain precedence, so examples and fenced source are never typeset. Dollar
 * delimiters require a non-numeric expression; use \( \) for numeric maths. */
function mathToken(source: string, block: boolean) {
  const opening = block ? /^(?: {0,3})(\\\[|\$\$)/ : /^(\\\(|\\\[|\$\$|\$)/;
  const match = source.match(opening);
  if (!match) return;
  const delimiter = match[1];
  const endDelimiter = delimiter === '\\(' ? '\\)' : delimiter === '\\[' ? '\\]' : delimiter;
  const start = match[0].length;
  let end = source.indexOf(endDelimiter, start);
  while (end >= 0 && source[end - 1] === '\\')
    end = source.indexOf(endDelimiter, end + endDelimiter.length);
  if (end < 0) return;
  const text = source.slice(start, end);
  if (
    delimiter === '$' &&
    (!text ||
      /\s/.test(text[0]) ||
      /\s/.test(text.at(-1)!) ||
      text.includes('\n') ||
      !/[A-Za-z\\=+^_{}]/.test(text))
  )
    return;
  let raw = source.slice(0, end + endDelimiter.length);
  if (block) raw += source.slice(raw.length).match(/^[ \t]*\n?/)?.[0] ?? '';
  return {
    type: block ? 'math_block' : 'math_inline',
    raw,
    text,
    displayMode: block || delimiter === '\\[' || delimiter === '$$',
  };
}

function parserFor(streaming: boolean, enhance = true) {
  const codeRenderer = new marked.Renderer();
  codeRenderer.code = streaming
    ? ({ text, lang }: Tokens.Code) =>
        `<figure class="code-block"><figcaption><span>${escape(lang?.split(/\s/)[0] || 'Code')}</span></figcaption><pre><code>${escape(text)}</code></pre></figure>`
    : (token: Tokens.Code) => codeHtml(token, enhance);
  const parser = new Marked({ breaks: true, renderer: codeRenderer });
  const renderMath = (token: Token) => {
    const source = ('text' in token ? token.text : '') as string;
    const display = ('displayMode' in token ? token.displayMode : false) as boolean;
    if (streaming || !enhance)
      return `<span class="math-source" data-math-source="${escape(source)}" data-math-display="${display}">${escape(token.raw)}</span>`;
    return `<span class="math-equation" data-math-source="${escape(source)}">${mathHtml(source, display, token.raw)}</span>`;
  };
  parser.use({
    extensions: [
      {
        name: 'math_block',
        level: 'block',
        start: (source) => source.search(/\\\[|\$\$/),
        tokenizer: (source) => mathToken(source, true),
        renderer: renderMath,
      },
      {
        name: 'math_inline',
        level: 'inline',
        start: (source) => source.search(/\\\(|\\\[|\$/),
        tokenizer: (source) => mathToken(source, false),
        renderer: renderMath,
      },
      { name: 'web_citation', renderer: (token) => token.html as string },
    ],
  });
  return parser;
}
const finalParser = parserFor(false);
const streamParser = parserFor(true);
const basicParser = parserFor(false, false);

/** Every path, including transient streams and malformed maths, is sanitised. */
export function renderMarkdown(value: string): string {
  return DOMPurify.sanitize(finalParser.parse(value) as string);
}
export function renderStreamingMarkdown(value: string): string {
  return DOMPurify.sanitize(streamParser.parse(value) as string);
}

/** Keep text files literal. A recognised suffix before .txt (for example
 * analysis.py.txt) supplies highlighting without broadening allowed uploads. */
export function textFileLanguage(name: string): string {
  const suffix =
    name
      .toLowerCase()
      .replace(/\.txt$/, '')
      .split('.')
      .at(-1) ?? '';
  return hljs.getLanguage(suffix) ? suffix : '';
}
export function renderCode(value: string, language: string): string {
  return DOMPurify.sanitize(
    renderer.code({ type: 'code', raw: value, text: value, lang: language }),
  );
}

type LocatedToken = {
  token: Token;
  container: Token[];
  start: number;
  end: number;
  children: LocatedToken[];
};
type Marker = { offset: number; removeEnd: number; html: string; position: number };

/** Convert scalar offsets explicitly: a JS string index counts UTF-16 code units. */
function scalarBoundaries(value: string): number[] {
  const boundaries = [0];
  for (const character of value) boundaries.push(boundaries.at(-1)! + character.length);
  return boundaries;
}

/** Tokens with source text altered by Markdown outdenting are deliberately skipped.
 * An uncertain association is less useful than preserving the answer and source list. */
function locateTokens(
  value: string,
  tokens: Token[],
  start = 0,
  end = value.length,
): LocatedToken[] {
  let cursor = start;
  const result: LocatedToken[] = [];
  for (const token of tokens) {
    if (!token.raw) continue;
    const offset = value.indexOf(token.raw, cursor);
    if (offset < 0 || offset + token.raw.length > end) continue;
    cursor = offset + token.raw.length;
    const node: LocatedToken = {
      token,
      container: tokens,
      start: offset,
      end: cursor,
      children: [],
    };
    if ('tokens' in token && Array.isArray(token.tokens))
      node.children.push(...locateTokens(value, token.tokens, offset, cursor));
    if (token.type === 'list')
      node.children.push(...locateTokens(value, (token as Tokens.List).items, offset, cursor));
    if (token.type === 'table') {
      const table = token as Tokens.Table;
      let cellCursor = offset;
      for (const row of [table.header, ...table.rows]) {
        for (const cell of row) {
          const cellOffset = value.indexOf(cell.text, cellCursor);
          if (cellOffset < 0 || cellOffset + cell.text.length > cursor) continue;
          node.children.push(
            ...locateTokens(value, cell.tokens, cellOffset, cellOffset + cell.text.length),
          );
          cellCursor = cellOffset + cell.text.length;
        }
      }
    }
    result.push(node);
  }
  return result;
}

const unsafeCitationToken = (token: Token) =>
  ['code', 'codespan', 'html', 'image', 'escape'].includes(token.type);

function overlapsCode(nodes: LocatedToken[], start: number, end: number): boolean {
  return nodes.some(
    (node) =>
      (unsafeCitationToken(node.token) && start < node.end && end > node.start) ||
      overlapsCode(node.children, start, end),
  );
}

function citationTarget(nodes: LocatedToken[], end: number): LocatedToken | null {
  for (const node of nodes) {
    if (end <= node.start || end > node.end) continue;
    // A marker must be outside an ordinary Markdown link, never an anchor inside an anchor.
    if (node.token.type === 'link') return node;
    if (node.children.length) {
      const child = citationTarget(node.children, end);
      if (child) {
        // At an emphasis boundary, place the marker after the closing delimiter.
        if (['strong', 'em', 'del'].includes(node.token.type) && end === child.end) return node;
        return child;
      }
    }
    if (['text', 'strong', 'em', 'del'].includes(node.token.type)) return node;
  }
  return null;
}

/** Insert trusted marker tokens into the existing Markdown parser, using only provider
 * annotations. Raw Markdown is never rewritten, and code/HTML annotations fail safely. */
export function renderCitedMarkdown(
  value: string,
  citations: Citation[] = [],
  sources: WebSource[] = [],
  enhance = true,
): { html: string; omitted: number } {
  const parser = enhance ? finalParser : basicParser;
  if (!citations.length)
    return { html: DOMPurify.sanitize(parser.parse(value) as string), omitted: 0 };
  const tokens = parser.lexer(value);
  const located = locateTokens(value, tokens);
  const boundaries = scalarBoundaries(value);
  const { byId } = displaySources(sources);
  const markers = new Map<LocatedToken, Marker[]>();
  let omitted = 0;
  for (const citation of [...citations].sort((a, b) => a.position - b.position)) {
    const source = byId.get(citation.sourceId);
    // An unpositioned provider citation is still present in Sources, without inventing a span.
    if (citation.startIndex == null && citation.endIndex == null) continue;
    const startIndex = citation.startIndex;
    const endIndex = citation.endIndex;
    if (
      !source ||
      citation.indexUnit !== 'unicode-scalar' ||
      startIndex == null ||
      endIndex == null ||
      !Number.isSafeInteger(startIndex) ||
      !Number.isSafeInteger(endIndex) ||
      startIndex < 0 ||
      endIndex <= startIndex ||
      endIndex >= boundaries.length
    ) {
      omitted++;
      continue;
    }
    const start = boundaries[startIndex];
    const end = boundaries[endIndex];
    // A cited passage may contain maths. The endpoint must still resolve to an
    // ordinary text token, so a citation cannot split an equation's source.
    const target = citationTarget(located, end);
    if (!target || overlapsCode(located, start, end)) {
      omitted++;
      continue;
    }
    const token = target.token;
    const rawOffset = end - target.start;
    let offset =
      token.type === 'text' && 'text' in token && token.raw === token.text
        ? rawOffset
        : token.raw.length;
    let removeEnd = offset;
    // These provider marker spellings are replaced only inside a verified annotation span.
    // Ordinary model-written Markdown links or bracketed numbers are never inferred as citations.
    const annotated = value.slice(start, end);
    const providerMarker =
      /^\[\d+\]$/.test(annotated) || /^\uE200cite\uE202[^\uE201]+\uE201$/.test(annotated);
    if (
      providerMarker &&
      start >= target.start &&
      end <= target.end &&
      ((token.type === 'text' && 'text' in token && token.raw === token.text) ||
        (start === target.start && end === target.end))
    ) {
      offset = start - target.start;
      removeEnd = end - target.start;
    }
    const entries = markers.get(target) ?? [];
    const html = `<a class="web-citation" data-web-citation="true" href="${escape(source.url)}" aria-label="Source ${source.number}: ${escape(source.title)}">[${source.number}]</a>`;
    if (!entries.some((entry) => entry.offset === offset && entry.html === html))
      entries.push({ offset, removeEnd, html, position: citation.position });
    markers.set(target, entries);
  }
  // Apply back to front within each token array so recorded sibling indices remain valid.
  for (const [target, entries] of [...markers].sort((a, b) => b[0].start - a[0].start)) {
    entries.sort((a, b) => a.offset - b.offset || a.position - b.position);
    const token = target.token;
    const replacement: Token[] = [];
    let offset = 0;
    for (const entry of entries) {
      if (token.type === 'text' && 'text' in token && token.raw === token.text) {
        if (entry.offset > offset)
          replacement.push({
            ...token,
            raw: token.raw.slice(offset, entry.offset),
            text: token.text.slice(offset, entry.offset),
          });
      } else if (offset === 0 && !(entry.offset === 0 && entry.removeEnd === token.raw.length))
        replacement.push(token);
      replacement.push({ type: 'web_citation', raw: '', html: entry.html });
      offset = Math.max(offset, entry.removeEnd);
    }
    if (
      token.type === 'text' &&
      'text' in token &&
      token.raw === token.text &&
      offset < token.raw.length
    )
      replacement.push({ ...token, raw: token.raw.slice(offset), text: token.text.slice(offset) });
    target.container.splice(target.container.indexOf(token), 1, ...replacement);
  }
  return { html: DOMPurify.sanitize(parser.parser(tokens)), omitted };
}

/** The first completed paint keeps safe structure, code copy and exact citation
 * semantics. Presentation is upgraded per element rather than reparsing the
 * whole response synchronously on the generation-state transition. */
export const renderBasicCitedMarkdown = (
  value: string,
  citations: Citation[] = [],
  sources: WebSource[] = [],
) => renderCitedMarkdown(value, citations, sources, false);

export function enhanceMarkdownElement(element: HTMLElement): void {
  if (element.matches('code[data-code-language]')) {
    const language = element.dataset.codeLanguage ?? '';
    if (language && hljs.getLanguage(language))
      element.innerHTML = DOMPurify.sanitize(
        hljs.highlight(element.textContent ?? '', { language, ignoreIllegals: true }).value,
      );
    element.classList.add('hljs');
  } else if (element.matches('.math-source[data-math-source]')) {
    element.innerHTML = DOMPurify.sanitize(
      mathHtml(
        element.dataset.mathSource ?? '',
        element.dataset.mathDisplay === 'true',
        element.textContent ?? '',
      ),
    );
    element.classList.replace('math-source', 'math-equation');
  }
}
