import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import ts from 'typescript';

const source = readFileSync(new URL('../src/lib/stream-state.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { appendStreamDelta, overlayStream } = await import(
  `data:text/javascript,${encodeURIComponent(compiled)}`
);

const event = (conversationId, messageId, delta) => ({
  conversationId,
  messageId,
  delta,
  done: false,
  error: null,
});
const message = (conversationId, id) => ({
  conversationId,
  id,
  content: '',
  status: 'partial',
  error: null,
});

test('deltas remain attached to their conversation during navigation', () => {
  const states = new Map();
  appendStreamDelta(states, event('a', 'a1', 'first '));
  appendStreamDelta(states, event('b', 'b1', 'other'));
  appendStreamDelta(states, event('a', 'a1', 'second'));
  assert.equal(overlayStream(states, 'a', [message('a', 'a1')])[0].content, 'first second');
  assert.equal(overlayStream(states, 'b', [message('b', 'b1')])[0].content, 'other');
  states.delete('a');
  assert.equal(overlayStream(states, 'a', [message('a', 'a1')])[0].content, '');
  assert.equal(states.get('b').text, 'other');
});

test('a new message ID cannot inherit an earlier stream buffer', () => {
  const states = new Map();
  appendStreamDelta(states, event('a', 'old', 'stale'));
  appendStreamDelta(states, event('a', 'new', 'fresh'));
  assert.equal(overlayStream(states, 'a', [message('a', 'new')])[0].content, 'fresh');
});
