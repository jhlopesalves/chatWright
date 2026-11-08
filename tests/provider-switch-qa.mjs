/** Offline provider-consent acceptance using the normal App and synthetic IPC. */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/provider-switch');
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
      page.on('pageerror', (e) => failures.push(String(e)));
      // Any attempted external I/O fails the harness; all catalogue/history data
      // come from browser-fixture.ts and no credentials are available here.
      await page.route('https://**/*', (route) => {
        failures.push(route.request().url());
        return route.abort();
      });
      const open = async (count) => {
        await page.goto(`${base}/tests/qa.html?count=${count}&privacy=true&theme=${theme}`);
        await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
      };
      const select = async (name) => {
        await page.getByRole('button', { name: /^Choose model:/ }).click();
        await page
          .getByRole('dialog', { name: 'Choose a model', exact: true })
          .getByRole('button', { name: new RegExp(name) })
          .click();
      };
      await open(2);
      await select('GPT-6.1 Sol');
      const dialog = page.getByRole('dialog', { name: 'Change provider', exact: true });
      await dialog.waitFor();
      const copy = await dialog.textContent();
      assert(
        copy.includes('OpenRouter') &&
          copy.includes('OpenAI Direct') &&
          copy.includes('prior messages and attachments'),
      );
      assert(
        (await page.getByRole('button', { name: /^Choose model:/ }).textContent()).includes(
          'Web model',
        ),
      );
      await page.screenshot({ path: `${output}/${theme}-${width}-confirmation.png` });
      await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
      assert(
        (await page.getByRole('button', { name: /^Choose model:/ }).textContent()).includes(
          'Web model',
        ),
      );
      await select('Second router model');
      assert.equal(await dialog.count(), 0);
      await select('GPT-6.1 Sol');
      await dialog.getByRole('button', { name: 'Change provider', exact: true }).click();
      await page.getByRole('button', { name: /^Choose model: GPT-6.1 Sol/ }).waitFor();
      assert.equal(await dialog.count(), 0);
      await open(0);
      await select('GPT-6.1 Sol');
      await page.getByRole('button', { name: /^Choose model: GPT-6.1 Sol/ }).waitFor();
      assert.equal(await dialog.count(), 0);
      if (width <= 700)
        await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
      await page.getByRole('button', { name: 'New chat', exact: true }).click();
      await select('GPT-6.1 Sol');
      assert.equal(await dialog.count(), 0);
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
    'Passed provider accept/cancel, same-provider model, empty and unsent conversation checks at desktop/mobile widths in both themes.',
  );
} finally {
  await browser.close();
}
