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

      // Assistant routes obey the same availability policy, including a saved
      // route whose credentials disappeared after it was configured.
      await page.goto(
        `${base}/tests/qa.html?count=2&privacy=true&navigation=personal&unconfigured=openrouter&theme=${theme}`,
      );
      const message = page.getByRole('textbox', { name: 'Message', exact: true });
      await message.fill('Keep this draft');
      const routeBefore = await page.getByRole('button', { name: /^Choose model:/ }).textContent();
      const preferences = () =>
        page.evaluate(() => [
          localStorage.getItem('personal-chat-recent-models'),
          localStorage.getItem('personal-chat-favourite-models-v1'),
        ]);
      const preferencesBefore = await preferences();
      const nav = async () => {
        if (width <= 700)
          await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
      };
      await nav();
      await page
        .getByRole('button', { name: 'New conversation with Personal', exact: true })
        .click();
      await page.getByRole('alert').filter({ hasText: 'Configure OpenRouter' }).waitFor();
      await page.getByRole('button', { name: 'Dismiss error', exact: true }).click();
      if (width <= 700)
        await page
          .locator('.navigation')
          .getByRole('button', { name: 'Close navigation', exact: true })
          .click();
      assert.equal(await message.inputValue(), 'Keep this draft');
      assert.equal(
        await page.getByRole('button', { name: /^Choose model:/ }).textContent(),
        routeBefore,
      );
      assert.deepEqual(await preferences(), preferencesBefore);
      assert.equal(await page.getByText('Unsaved · Personal', { exact: true }).count(), 0);
      await nav();
      const editAssistant = async () => {
        const button = page.getByRole('button', { name: 'Edit assistant Personal', exact: true });
        await button.locator('..').hover();
        await button.click();
      };
      await editAssistant();
      const editor = page.getByRole('dialog', { name: 'Edit assistant', exact: true });
      await editor.getByRole('button', { name: /^Choose model: Web model/ }).click();
      const assistantPicker = editor.getByRole('dialog', { name: 'Choose a model', exact: true });
      const search = assistantPicker.getByRole('textbox', { name: 'Search models' });
      await search.fill('Web model');
      const cached = assistantPicker.getByRole('button', {
        name: /Web model.*Provider not configured/,
      });
      assert.equal(await cached.getAttribute('aria-disabled'), 'true');
      await cached.click({ force: true });
      await cached.focus();
      await page.keyboard.press('Enter');
      await page.keyboard.press('Space');
      await search.focus();
      await page.keyboard.press('Enter');
      assert(await assistantPicker.isVisible());
      assert.deepEqual(await preferences(), preferencesBefore);
      await page.keyboard.press('Escape');
      assert(await editor.isVisible());
      const editorClose = editor.getByRole('button', { name: 'Close', exact: true });
      const editorSave = editor.getByRole('button', { name: 'Save assistant', exact: true });
      await editorClose.focus();
      await page.keyboard.press('Shift+Tab');
      assert(await editorSave.evaluate((element) => document.activeElement === element));
      await page.keyboard.press('Tab');
      assert(await editorClose.evaluate((element) => document.activeElement === element));
      await page.screenshot({ path: `${output}/${theme}-${width}-assistant-unavailable.png` });
      await editor.getByLabel('Description', { exact: true }).fill('Edited while unavailable');
      await editor.getByRole('button', { name: 'Save assistant', exact: true }).click();
      await editor.waitFor({ state: 'detached' });
      if (width <= 700) {
        // The editor restores the still-open navigation drawer.
        await page
          .locator('.navigation')
          .getByRole('button', { name: 'Close navigation', exact: true })
          .click();
        await nav();
      }
      await editAssistant();
      assert.equal(
        await editor.getByLabel('Description', { exact: true }).inputValue(),
        'Edited while unavailable',
      );
      await editor.getByLabel('Name', { exact: true }).fill('Unsaved rename');
      const configureAssistant = async () => {
        await editor.getByRole('button', { name: /^Choose model: Web model/ }).click();
        await assistantPicker
          .getByRole('button', { name: 'Configure providers', exact: true })
          .click();
        await editor.getByText('Discard unsaved changes?', { exact: true }).waitFor();
      };
      await configureAssistant();
      await editor.getByRole('button', { name: 'Keep editing', exact: true }).click();
      assert.equal(await editor.getByLabel('Name', { exact: true }).inputValue(), 'Unsaved rename');
      await configureAssistant();
      await editor.getByRole('button', { name: 'Discard changes', exact: true }).click();
      await settings.waitFor();
      assert.equal(
        await page.getByRole('dialog', { name: 'Edit assistant', exact: true }).count(),
        0,
      );
      const provider = settings.getByRole('region', { name: 'OpenRouter settings', exact: true });
      await provider.getByLabel('API key', { exact: true }).fill('synthetic-test-key');
      await settings.getByRole('button', { name: 'Save changes', exact: true }).click();
      await settings.waitFor({ state: 'detached' });
      // Tab must reach visible, non-inert controls after all dialog replacements.
      await page.keyboard.press('Tab');
      assert(
        await page.evaluate(
          () =>
            !!document.activeElement?.getClientRects().length &&
            !document.activeElement.closest('[inert]'),
        ),
      );
      if (
        width <= 700 &&
        !(await page
          .getByRole('button', { name: 'New conversation with Personal', exact: true })
          .isVisible())
      )
        await nav();
      await page
        .getByRole('button', { name: 'New conversation with Personal', exact: true })
        .click();
      await page.getByText('Unsaved · Personal', { exact: true }).waitFor();
      await page.getByRole('button', { name: /^Choose model: Web model/ }).waitFor();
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
    'Passed provider consent and assistant availability/edit/configuration checks at desktop/mobile widths in both themes.',
  );
} finally {
  await browser.close();
}
