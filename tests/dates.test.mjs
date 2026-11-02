import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import ts from 'typescript';
const source = readFileSync(new URL('../src/lib/dates.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
}).outputText;
const moduleUrl = `data:text/javascript,${encodeURIComponent(compiled)}`;
function keys(timezone, values) {
  return JSON.parse(
    execFileSync(
      process.execPath,
      [
        '--input-type=module',
        '-e',
        `const { localDateKey } = await import(${JSON.stringify(moduleUrl)}); process.stdout.write(JSON.stringify(${JSON.stringify(values)}.map(localDateKey)));`,
      ],
      { env: { ...process.env, TZ: timezone }, encoding: 'utf8' },
    ),
  );
}
test('date separators follow São Paulo midnight rather than UTC midnight', () => {
  const dates = keys('America/Sao_Paulo', ['2026-10-08T02:59:00Z', '2026-10-08T03:01:00Z']);
  assert.notEqual(dates[0], dates[1]);
});
test('DST repeated and skipped hours stay within the same local calendar day', () => {
  const fall = keys('America/New_York', ['2026-11-01T05:30:00Z', '2026-11-01T06:30:00Z']);
  const spring = keys('America/New_York', ['2026-03-08T06:59:00Z', '2026-03-08T07:01:00Z']);
  assert.equal(fall[0], fall[1]);
  assert.equal(spring[0], spring[1]);
});
test('page adjacency produces one boundary at local midnight and none at DST skips/repeats', () => {
  for (const [timezone, previous, current, expected] of [
    ['America/Sao_Paulo', '2026-10-08T02:59:00Z', '2026-10-08T03:01:00Z', true],
    ['America/New_York', '2026-11-01T05:30:00Z', '2026-11-01T06:30:00Z', false],
    ['America/New_York', '2026-03-08T06:59:00Z', '2026-03-08T07:01:00Z', false],
  ]) {
    const result = execFileSync(
      process.execPath,
      [
        '--input-type=module',
        '-e',
        `const { startsLocalDate } = await import(${JSON.stringify(moduleUrl)}); process.stdout.write(JSON.stringify(startsLocalDate(${JSON.stringify(current)}, ${JSON.stringify(previous)})));`,
      ],
      { env: { ...process.env, TZ: timezone }, encoding: 'utf8' },
    );
    assert.equal(JSON.parse(result), expected);
  }
});

test('history grouping uses local calendar ranges across DST and month boundaries', () => {
  for (const [timezone, now, values, expected] of [
    [
      'America/Sao_Paulo',
      '2026-11-01T03:30:00Z',
      [
        '2026-11-01T03:01:00Z',
        '2026-11-01T02:59:00Z',
        '2026-10-25T12:00:00Z',
        '2026-10-02T12:00:00Z',
        '2026-10-01T12:00:00Z',
      ],
      ['Today', 'Yesterday', 'Previous 7 days', 'Previous 30 days', 'Older'],
    ],
    [
      'America/New_York',
      '2026-11-02T05:30:00Z',
      ['2026-11-01T04:15:00Z', '2026-10-26T04:15:00Z'],
      ['Yesterday', 'Previous 7 days'],
    ],
  ]) {
    const result = execFileSync(
      process.execPath,
      [
        '--input-type=module',
        '-e',
        `const { historyDateGroup } = await import(${JSON.stringify(moduleUrl)}); process.stdout.write(JSON.stringify(${JSON.stringify(values)}.map(value => historyDateGroup(value, new Date(${JSON.stringify(now)})))));`,
      ],
      { env: { ...process.env, TZ: timezone }, encoding: 'utf8' },
    );
    assert.deepEqual(JSON.parse(result), expected);
  }
});

test('catalogue timestamps use local today/yesterday across midnight and DST, retaining years for older dates', () => {
  for (const [timezone, now, today, yesterday] of [
    ['America/Sao_Paulo', '2026-11-01T03:30:00Z', '2026-11-01T03:01:00Z', '2026-11-01T02:59:00Z'],
    ['America/New_York', '2026-11-02T05:30:00Z', '2026-11-02T05:01:00Z', '2026-11-01T04:15:00Z'],
  ]) {
    const result = execFileSync(
      process.execPath,
      [
        '--input-type=module',
        '-e',
        `const { catalogueUpdatedLabel } = await import(${JSON.stringify(moduleUrl)}); process.stdout.write(JSON.stringify(${JSON.stringify([today, yesterday, '2025-01-01T12:00:00Z', 'invalid'])}.map(value => catalogueUpdatedLabel(value, new Date(${JSON.stringify(now)})))));`,
      ],
      { env: { ...process.env, TZ: timezone }, encoding: 'utf8' },
    );
    const labels = JSON.parse(result);
    assert.deepEqual(labels.slice(0, 2), ['Updated today', 'Updated yesterday']);
    assert.match(labels[2], /Updated.*2025/);
    assert.doesNotMatch(labels[2], /\d:\d/);
    assert.equal(labels[3], 'Update time unavailable');
  }
});
