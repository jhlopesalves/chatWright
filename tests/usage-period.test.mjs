import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import ts from 'typescript';

const source = readFileSync(new URL('../src/lib/usage.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
}).outputText;
const moduleUrl = `data:text/javascript,${encodeURIComponent(compiled)}`;

function periods(timezone, instant) {
  // A fresh process isolates TZ and verifies the real runtime's local calendar.
  return JSON.parse(
    execFileSync(
      process.execPath,
      [
        '--input-type=module',
        '-e',
        `
    const { localUsagePeriod } = await import(${JSON.stringify(moduleUrl)});
    const now = new Date(${JSON.stringify(instant)});
    process.stdout.write(JSON.stringify({ day: localUsagePeriod('day', now), month: localUsagePeriod('month', now) }));
  `,
      ],
      { env: { ...process.env, TZ: timezone }, encoding: 'utf8' },
    ),
  );
}

test('São Paulo local periods cross the UTC date and month boundary', () => {
  const result = periods('America/Sao_Paulo', '2026-10-01T02:30:00.000Z');
  assert.deepEqual(result.day, {
    since: '2026-09-30T03:00:00.000Z',
    until: '2026-10-01T02:30:00.000Z',
  });
  assert.equal(result.month.since, '2026-09-01T03:00:00.000Z');
});

test('positive non-hour offsets use the local boundary', () => {
  const result = periods('Asia/Kolkata', '2026-10-01T02:30:00.000Z');
  assert.equal(result.day.since, '2026-09-30T18:30:00.000Z');
  assert.equal(result.month.since, '2026-09-30T18:30:00.000Z');
});

test('DST periods use the offset at the start rather than the current offset', () => {
  const result = periods('America/New_York', '2026-03-08T16:00:00.000Z');
  assert.equal(result.day.since, '2026-03-08T05:00:00.000Z');
  assert.equal(result.month.since, '2026-03-01T05:00:00.000Z');
});

test('cost precision adapts and preserves tiny non-zero values', async () => {
  const { formatUsd } = await import(moduleUrl);
  assert.equal(formatUsd(14.82), '$14.82');
  assert.equal(formatUsd(0.0192), '$0.0192');
  assert.equal(formatUsd(0.00003), '$0.0000300');
  assert.equal(formatUsd(0), '$0.00');
  assert.equal(formatUsd(0.000000001), '<$0.0000001');
});
