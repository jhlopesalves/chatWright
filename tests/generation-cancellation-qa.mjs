/** Offline lifecycle acceptance through the normal App. Preparation barriers are
 * released explicitly; no elapsed-time assertion proves cancellation or discard. */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/generation-cancellation');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = [];
try {
  for (const theme of ['light', 'dark'])
    for (const width of [1440, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 950 } });
      const failures = [];
      page.on('pageerror', (error) => failures.push(String(error)));
      await page.route('https://**/*', (route) => {
        failures.push(route.request().url());
        return route.abort();
      });
      await page.goto(`${base}/tests/qa.html?count=0&privacy=true&theme=${theme}`);
      await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
      await page.evaluate(async () => {
        const { api } = await import('/src/lib/api.ts');
        const { send, stop, startChat } = api;
        const fixture = (window.lifecycleFixture = {
          blockSend: true,
          ready: false,
          cancelled: false,
          staleSuccess: false,
          providerCalls: 0,
          stopped: [],
          preparationId: null,
          release: null,
          conversations: api.conversations,
        });
        const barrier = () => {
          fixture.cancelled = false;
          fixture.ready = true;
          return new Promise((resolve) => {
            fixture.release = resolve;
          }).then(() => {
            fixture.ready = false;
          });
        };
        api.send = async (...args) => {
          if (fixture.blockSend) {
            await barrier();
          }
          const result = await send(...args);
          fixture.providerCalls++;
          return result;
        };
        api.startChat = async (input, ...args) => {
          fixture.preparationId = input.preparationId;
          const accepted = fixture.staleSuccess ? await startChat(input, ...args) : null;
          await barrier();
          if (fixture.cancelled && !fixture.staleSuccess) throw 'Cancelled';
          return accepted ?? startChat(input, ...args);
        };
        api.stop = async (id, operationId) => {
          fixture.stopped.push(id);
          fixture.cancelled = true;
          return stop(id, operationId);
        };
      });
      const navigate = async (name) => {
        if (width <= 700)
          await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
        await page.getByRole('button', { name, exact: true }).click();
      };
      const picker = page.getByRole('button', { name: /^Choose model:/ });
      const input = page.getByRole('textbox', { name: 'Message', exact: true });
      await input.fill('Preparation cancellation fixture');
      await page.getByRole('button', { name: 'Send', exact: true }).click();
      await page.waitForFunction(() => window.lifecycleFixture.ready);
      assert(await picker.isDisabled());
      assert(await page.getByRole('button', { name: 'Stop', exact: true }).isEnabled());
      await page.screenshot({ path: `${output}/${theme}-${width}-preparing.png` });
      await navigate('Another conversation');
      assert(await picker.isEnabled());
      await navigate('Technical conversation');
      await page.getByRole('button', { name: 'Stop', exact: true }).click();
      await page.evaluate(() => window.lifecycleFixture.release());
      await page.getByRole('button', { name: 'Send', exact: true }).waitFor();
      assert(await picker.isEnabled());
      assert.equal(await page.getByRole('alert').count(), 0);
      assert.equal(await input.inputValue(), 'Preparation cancellation fixture');
      assert.equal(await page.evaluate(() => window.lifecycleFixture.providerCalls), 0);

      await page.evaluate(() => {
        window.lifecycleFixture.blockSend = false;
      });
      await page.getByRole('button', { name: 'Send', exact: true }).click();
      await page.getByText('Generating…', { exact: true }).waitFor();
      assert(await picker.isDisabled());
      await page.getByRole('button', { name: 'Stop', exact: true }).click();
      await page.getByRole('button', { name: 'Send', exact: true }).waitFor();
      assert(await picker.isEnabled());
      assert.equal(await page.getByRole('alert').count(), 0);

      await navigate('New chat');
      const before = await page.evaluate(async () =>
        (await window.lifecycleFixture.conversations()).map((c) => c.id),
      );
      await input.fill('Pending cancellation fixture');
      await page.getByRole('button', { name: 'Send', exact: true }).click();
      await page.waitForFunction(() => window.lifecycleFixture.ready);
      await page.getByRole('button', { name: 'Stop', exact: true }).click();
      assert(
        await page.evaluate(() => {
          const f = window.lifecycleFixture;
          return f.preparationId.startsWith('pending:') && f.stopped.at(-1) === f.preparationId;
        }),
      );
      await page.evaluate(() => window.lifecycleFixture.release());
      await page.getByRole('button', { name: 'Send', exact: true }).waitFor();
      assert(await picker.isEnabled());
      assert.equal(await page.getByRole('alert').count(), 0);

      await page.evaluate(() => {
        window.lifecycleFixture.staleSuccess = true;
      });
      await page.getByRole('button', { name: 'Send', exact: true }).click();
      await page.waitForFunction(() => window.lifecycleFixture.ready);
      await page.getByRole('button', { name: 'Conversation actions', exact: true }).click();
      await page.getByRole('menuitem', { name: 'Discard unsaved chat', exact: true }).click();
      await page
        .getByRole('dialog', { name: 'Discard unsaved chat', exact: true })
        .getByRole('button', { name: 'Discard chat', exact: true })
        .click();
      await page.waitForFunction(() => window.lifecycleFixture.cancelled);
      await page.evaluate(() => window.lifecycleFixture.release());
      await page.waitForFunction(() => !document.querySelector('.chat-heading'));
      const after = await page.evaluate(async () =>
        (await window.lifecycleFixture.conversations()).map((c) => c.id),
      );
      assert.deepEqual(after, before);
      assert.equal(await page.evaluate(() => window.lifecycleFixture.providerCalls), 1);
      assert.equal(
        await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
        true,
      );
      assert.deepEqual(failures, []);
      results.push({ theme, width, status: 'passed' });
      await page.close();
    }
  await writeFile(`${output}/results.json`, JSON.stringify(results, null, 2));
  console.log(
    'Passed preparation/active Stop, pending identity/discard, route locking and independent navigation in both themes at desktop/mobile widths.',
  );
} finally {
  await browser.close();
}
