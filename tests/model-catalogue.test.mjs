import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import ts from 'typescript';

const source = readFileSync(new URL('../src/lib/model-catalogue.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { catalogueGroups } = await import(`data:text/javascript,${encodeURIComponent(compiled)}`);

test('direct model knowledge comes from capability metadata and preserves provider identity', () => {
  const models = [
    { providerId: 'openai', id: 'gpt-6.1-sol', name: 'GPT-6.1 Sol', responsesCompatible: true },
    { providerId: 'openai', id: 'future-text', name: 'Future Text', responsesCompatible: null },
    { providerId: 'openrouter', id: 'gpt-6.1-sol', name: 'GPT-6.1 Sol', responsesCompatible: null },
  ];
  const all = catalogueGroups(models, '');
  assert.deepEqual(
    all.knownDirect.map((m) => m.id),
    ['gpt-6.1-sol'],
  );
  assert.deepEqual(
    all.unverifiedDirect.map((m) => m.id),
    ['future-text'],
  );
  assert.equal(all.openRouter[0].providerId, 'openrouter');
  const searched = catalogueGroups(models, 'gpt-6.1-sol');
  assert.equal(searched.knownDirect.length, 1);
  assert.equal(searched.openRouter.length, 1);
  assert.equal(catalogueGroups(models, 'future').unverifiedDirect.length, 1);
});
