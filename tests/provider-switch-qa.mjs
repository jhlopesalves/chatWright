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
      // Preserve real scroll containers, responsive panes, filters and focus
      // through a temporary replacement by the sole consent dialog.
      await page.goto(`${base}/tests/qa.html?count=2&privacy=true&catalogue=full&theme=${theme}`);
      await page.getByRole('button', { name: /^Choose model:/ }).waitFor();
      if (width <= 700)
        await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
      await page.getByRole('button', { name: 'Explore models', exact: true }).click();
      const explorer = page.getByRole('dialog', { name: 'Model Explorer', exact: true });
      await explorer.getByRole('searchbox').waitFor();
      if (!(await explorer.locator('.explorer-filters select').nth(0).isVisible()))
        await explorer.locator('.explorer-filter-panel > summary').click();
      await explorer.locator('.explorer-filters select').nth(0).waitFor();
      // Native details dispatches toggle asynchronously; let its Svelte state
      // settle before changing another control in the same responsive pane.
      await page.evaluate(
        () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
      );
      await explorer.getByRole('searchbox').fill('Research model');
      await explorer.locator('.explorer-filters select').nth(0).selectOption('openai');
      await explorer.locator('.explorer-filters select').nth(2).selectOption('context');
      await explorer.getByLabel('Tool calling').check();
      await explorer
        .getByRole('button', { name: /^Inspect Research model/ })
        .first()
        .click();
      const use = explorer.getByRole('button', { name: 'Use in this conversation', exact: true });
      for (const cancel of ['Cancel', 'Escape', 'Close']) {
        await use.focus();
        await explorer.locator('.explorer-browse').evaluate((element) => {
          element.scrollTop = 180;
        });
        const before = await explorer.evaluate((element) => ({
          results: element.querySelector('.explorer-browse').scrollTop,
          detail: element.querySelector('.explorer-detail').scrollTop,
          inspected: element
            .querySelector('.explorer-model-name[aria-pressed=true]')
            .getAttribute('aria-label'),
        }));
        await use.click();
        await dialog.waitFor();
        assert.equal(await page.getByRole('dialog').count(), 1);
        await page.keyboard.press('Tab');
        assert(await dialog.evaluate((element) => element.contains(document.activeElement)));
        if (cancel === 'Escape') await page.keyboard.press('Escape');
        else await dialog.getByRole('button', { name: cancel, exact: true }).click();
        await explorer.waitFor();
        await page.waitForFunction(
          () => document.activeElement?.textContent?.trim() === 'Use in this conversation',
        );
        assert.equal(await explorer.locator('input[type=search]').inputValue(), 'Research model');
        assert.equal(await explorer.locator('select').first().inputValue(), 'openai');
        assert.equal(
          await explorer.locator('.explorer-filters select').nth(2).inputValue(),
          'context',
        );
        assert(await explorer.getByLabel('Tool calling').isChecked());
        const after = await explorer.evaluate((element) => ({
          results: element.querySelector('.explorer-browse').scrollTop,
          detail: element.querySelector('.explorer-detail').scrollTop,
          inspected: element
            .querySelector('.explorer-model-name[aria-pressed=true]')
            .getAttribute('aria-label'),
        }));
        assert.deepEqual(after, before);
        if (width > 700) assert(before.results > 0, 'desktop result scroll was exercised');
      }
      await use.click();
      await dialog.getByRole('button', { name: 'Change provider', exact: true }).click();
      await page.getByRole('button', { name: /^Choose model: Research model/ }).waitFor();
      assert.equal(await page.getByRole('dialog').count(), 0);
      assert(
        await page.evaluate(
          () =>
            !!document.activeElement?.getClientRects().length &&
            !document.activeElement.closest('[inert]'),
        ),
      );

      // A cached model with no credentials remains inspectable, without a route write.
      await page.goto(
        `${base}/tests/qa.html?count=2&privacy=true&unconfigured=openai&theme=${theme}`,
      );
      await page.getByRole('button', { name: /^Choose model:/ }).click();
      const picker = page.getByRole('dialog', { name: 'Choose a model', exact: true });
      await picker.getByRole('textbox', { name: 'Search models' }).fill('GPT-6.1');
      const unavailable = picker.getByRole('button', {
        name: /GPT-6.1 Sol.*Provider not configured/,
      });
      assert.equal(await unavailable.getAttribute('aria-disabled'), 'true');
      await unavailable.click({ force: true });
      await picker.getByRole('textbox', { name: 'Search models' }).press('Enter');
      assert(await picker.isVisible());
      assert.equal(await dialog.count(), 0);
      await picker.getByRole('button', { name: 'Configure providers', exact: true }).click();
      const settings = page.getByRole('dialog', { name: 'Settings', exact: true });
      await settings.getByRole('region', { name: 'OpenAI Direct settings' }).waitFor();
      assert.equal(await page.getByRole('dialog').count(), 1);
      await page.keyboard.press('Escape');
      await open(2);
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
