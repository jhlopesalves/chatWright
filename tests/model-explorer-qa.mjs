/** Offline, real-App acceptance and responsive model discovery checks. */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/model-explorer/browser');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = [];
try {
  for (const theme of ['light', 'dark']) {
    for (const [width, height] of [
      [1440, 1000],
      [1024, 800],
      [850, 900],
      [700, 900],
      [390, 844],
      [320, 740],
      [812, 390],
    ]) {
      const page = await browser.newPage({ viewport: { width, height }, reducedMotion: 'reduce' });
      const failures = [];
      page.on('pageerror', (error) => failures.push(String(error)));
      await page.route('https://**/*', (route) => {
        failures.push(route.request().url());
        return route.abort();
      });
      await page.goto(`${base}/tests/qa.html?count=2&privacy=true&explorer=full&theme=${theme}`);
      const trigger = page.getByRole('button', { name: /^Choose model:/ });
      await trigger.waitFor();
      await trigger.click();
      const picker = page.getByRole('dialog', { name: 'Choose a model', exact: true });
      await picker.getByRole('button', { name: 'Explore models', exact: true }).click();
      const explorer = page.getByRole('dialog', { name: 'Model Explorer', exact: true });
      await explorer.waitFor();
      assert.equal(await picker.count(), 0);
      assert.equal(await page.getByRole('dialog').count(), 1);
      await page.waitForFunction(() => document.activeElement?.getAttribute('type') === 'search');
      assert.equal(
        await explorer.getByRole('button', { name: 'Inspect Image generator' }).count(),
        0,
      );
      assert.equal(
        await explorer.getByRole('button', { name: 'Inspect Unverified Direct' }).count(),
        0,
      );
      // Opening reflects the active conversation while narrow screens keep browsing visible.
      assert.equal(
        await explorer
          .getByRole('button', { name: 'Inspect Web model', exact: true })
          .getAttribute('aria-pressed'),
        'true',
      );
      assert.equal(await explorer.locator('.explorer-browse').isVisible(), true);
      const surfaces = await explorer.evaluate((dialog) =>
        ['.explorer-browse', '.explorer-detail', 'header'].map(
          (selector) => getComputedStyle(dialog.querySelector(selector)).backgroundColor,
        ),
      );
      assert.deepEqual(
        surfaces,
        Array(3).fill(theme === 'light' ? 'rgb(255, 255, 255)' : 'rgb(35, 36, 38)'),
      );
      await page.screenshot({ path: `${output}/${theme}-${width}x${height}-browse.png` });
      await explorer.getByRole('searchbox').fill('multilingual');
      assert.equal(await explorer.getByRole('button', { name: /^Inspect / }).count(), 1);
      await explorer.getByRole('button', { name: 'Favourite Example: Atlas', exact: true }).click();
      assert.equal((await trigger.textContent()).trim(), 'Web model');
      await explorer.getByRole('button', { name: 'Inspect Example: Atlas', exact: true }).click();
      await page.waitForFunction(() => document.activeElement?.textContent === 'Example: Atlas');
      assert.equal(await explorer.locator('.expanded-details').getAttribute('open'), null);
      const technicalSummary = explorer.locator('.expanded-details > summary');
      await technicalSummary.click();
      await explorer.getByText('1 Jun 2027', { exact: true }).waitFor();
      await technicalSummary.click();
      // Return to the profile start after checking the secondary section.
      await explorer.locator('.explorer-detail').evaluate((element) => {
        element.scrollTop = 0;
      });
      assert(await explorer.getByRole('button', { name: 'Use in this conversation' }).isEnabled());
      assert(
        (await explorer.locator('.explorer-detail').textContent()).includes('provider-reported'),
      );
      assert((await explorer.locator('.explorer-detail').textContent()).includes('1 Jun 2027'));
      await page.screenshot({ path: `${output}/${theme}-${width}x${height}-detail.png` });
      const overflow = await explorer.evaluate((dialog) =>
        [dialog, ...dialog.querySelectorAll('.model-explorer, .explorer-browse, .explorer-detail')]
          .filter((element) => element.getClientRects().length)
          .map((element) => ({
            name: element.className,
            client: element.clientWidth,
            scroll: element.scrollWidth,
          }))
          .filter((value) => value.scroll > value.client + 1),
      );
      assert.deepEqual(overflow, [], `${theme}/${width}: horizontal overflow`);
      assert.equal(
        await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
        true,
      );
      if (width <= 850) {
        const last = explorer.getByRole('button', { name: 'Remove favourite', exact: true });
        // The actual last focusable element is a rule summary in the details pane.
        const focusable = await explorer
          .locator('button, input, select, summary')
          .evaluateAll((elements) =>
            elements
              .filter((element) => element.getClientRects().length && !element.disabled)
              .map((element) => element.outerHTML),
          );
        assert(focusable.length > 0);
        await explorer.getByRole('button', { name: 'Close', exact: true }).focus();
        await page.keyboard.press('Shift+Tab');
        assert(await page.evaluate(() => !!document.activeElement?.getClientRects().length));
        await explorer.getByRole('button', { name: 'Back to models' }).click();
        assert.equal(
          await explorer
            .getByRole('button', { name: 'Inspect Example: Atlas', exact: true })
            .evaluate((element) => element === document.activeElement),
          true,
        );
      }
      await explorer.getByRole('button', { name: 'Reset filters', exact: true }).click();
      if (!(await explorer.getByRole('checkbox', { name: 'Free tokens', exact: true }).isVisible()))
        await explorer.locator('.explorer-filter-panel > summary').click();
      await explorer.getByRole('checkbox', { name: 'Free tokens', exact: true }).check();
      assert.equal(await explorer.getByRole('button', { name: /^Inspect / }).count(), 1);
      await explorer
        .getByRole('button', { name: 'Inspect Example: Free text', exact: true })
        .click();
      await explorer.getByRole('button', { name: 'Start new chat', exact: true }).click();
      await page.getByRole('button', { name: /^Choose model: Free text/ }).waitFor();
      assert.equal(await page.getByRole('dialog').count(), 0);
      await page.getByRole('button', { name: /^Choose model:/ }).click();
      assert(await picker.getByRole('heading', { name: 'Favourites', exact: true }).isVisible());
      assert(await picker.getByRole('heading', { name: 'Recently used', exact: true }).isVisible());
      if (width <= 700) {
        const undersized = await picker.locator('button, input, summary').evaluateAll((elements) =>
          elements
            .filter((element) => element.getClientRects().length && !element.disabled)
            .map((element) => ({
              label: element.getAttribute('aria-label') || element.textContent,
              width: element.getBoundingClientRect().width,
              height: element.getBoundingClientRect().height,
            }))
            .filter((element) => element.width < 43 || element.height < 43),
        );
        assert.deepEqual(undersized, []);
      }
      await page.keyboard.press('ArrowDown');
      assert(await page.evaluate(() => document.activeElement?.classList.contains('model-choice')));
      await page.keyboard.press('Tab');
      assert(
        await page.evaluate(() => document.activeElement?.classList.contains('quick-favourite')),
      );
      await page.screenshot({ path: `${output}/${theme}-${width}x${height}-picker.png` });
      await page.keyboard.press('Escape');
      assert(
        await page
          .getByRole('button', { name: /^Choose model:/ })
          .evaluate((element) => element === document.activeElement),
      );
      await page.reload();
      await page.getByRole('button', { name: /^Choose model:/ }).click();
      assert(await picker.getByRole('heading', { name: 'Favourites', exact: true }).isVisible());
      await picker.getByRole('button', { name: 'Explore models', exact: true }).click();
      await explorer.getByRole('searchbox').fill('GPT-6.1');
      await explorer.getByRole('button', { name: 'Inspect GPT-6.1 Sol', exact: true }).click();
      await explorer.getByRole('button', { name: 'Use in this conversation', exact: true }).click();
      const consent = page.getByRole('dialog', { name: 'Change provider', exact: true });
      await consent.waitFor();
      assert.equal(await page.getByRole('dialog').count(), 1);
      assert.equal(await explorer.count(), 0);
      await consent.getByRole('button', { name: 'Cancel', exact: true }).click();
      await explorer.waitFor();
      assert.equal(await explorer.locator('input[type=search]').inputValue(), 'GPT-6.1');
      assert.equal(
        await explorer
          .getByRole('button', { name: 'Inspect GPT-6.1 Sol', exact: true, includeHidden: true })
          .getAttribute('aria-pressed'),
        'true',
      );
      await page.waitForFunction(
        () => document.activeElement?.textContent?.trim() === 'Use in this conversation',
      );
      assert(
        (await page.getByRole('button', { name: /^Choose model:/ }).textContent()).includes(
          'Web model',
        ),
      );
      await page.keyboard.press('Escape');
      assert.equal(await explorer.count(), 0);
      assert(await page.evaluate(() => !!document.activeElement?.getClientRects().length));
      assert.deepEqual(failures, []);
      results.push({
        theme,
        width,
        height,
        status: 'passed',
        overflow,
        noExternalRequests: true,
        favouritePersistence: true,
        explicitNewRoute: true,
        providerConsent: true,
      });
      await page.close();
    }
  }
  for (const theme of ['light', 'dark']) {
    for (const [width, height] of [
      [1440, 1000],
      [390, 844],
      [320, 740],
    ]) {
      for (const scenario of ['empty', 'missing', 'stress']) {
        const page = await browser.newPage({
          viewport: { width, height },
          reducedMotion: 'reduce',
        });
        const failures = [];
        page.on('pageerror', (error) => failures.push(String(error)));
        await page.route('https://**/*', (route) => {
          failures.push(route.request().url());
          return route.abort();
        });
        await page.goto(
          `${base}/tests/qa.html?count=2&privacy=true&explorer=${scenario}&theme=${theme}`,
        );
        if (width <= 700)
          await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
        await page.getByRole('button', { name: 'Explore models', exact: true }).click();
        const explorer = page.getByRole('dialog', { name: 'Model Explorer', exact: true });
        await explorer.waitFor();
        if (scenario === 'empty') {
          assert.equal(await explorer.getByRole('button', { name: /^Inspect / }).count(), 0);
          assert(await explorer.getByText('No cached models yet', { exact: true }).isVisible());
          assert(
            await explorer
              .getByRole('button', { name: 'Refresh catalogue', exact: true })
              .isVisible(),
          );
        } else {
          const card =
            scenario === 'missing'
              ? explorer.getByRole('button', { name: 'Inspect Web model', exact: true })
              : explorer.getByRole('button', { name: /^Inspect Example: A research/ });
          await card.click();
          if (scenario === 'missing') {
            assert(
              await explorer
                .getByText('No description supplied by this catalogue.', { exact: true })
                .isVisible(),
            );
            assert(await explorer.getByText(/^Not reported: context window/).isVisible());
          }
          if (scenario === 'stress') {
            const description = explorer.locator('.explorer-detail-title .model-description');
            assert((await description.textContent()).length < 330);
            await explorer
              .getByRole('button', { name: 'Read full description', exact: true })
              .click();
            assert((await description.textContent()).includes('UnbrokenDescription'));
            await explorer.getByRole('button', { name: 'Show less', exact: true }).click();
          }
          const summary = explorer.locator('.expanded-details > summary');
          await summary.click();
          await explorer.locator('.explorer-detail').evaluate((element) => {
            element.scrollTop = element.scrollHeight;
          });
          await page.screenshot({ path: `${output}/${theme}-${width}-${scenario}-technical.png` });
          await summary.click();
          await explorer.locator('.explorer-detail').evaluate((element) => {
            element.scrollTop = 0;
          });
        }
        const overflow = await explorer.evaluate((dialog) =>
          [
            dialog,
            ...dialog.querySelectorAll('.model-explorer, .explorer-browse, .explorer-detail'),
          ]
            .filter((element) => element.getClientRects().length)
            .filter((element) => element.scrollWidth > element.clientWidth + 1)
            .map((element) => element.className),
        );
        assert.deepEqual(overflow, [], `${theme}/${width}/${scenario}: horizontal overflow`);
        await page.screenshot({ path: `${output}/${theme}-${width}-${scenario}.png` });
        assert.deepEqual(failures, []);
        results.push({
          theme,
          width,
          height,
          scenario,
          status: 'passed',
          overflow,
          noExternalRequests: true,
        });
        await page.close();
      }
    }
  }
  // Startup failures remain local to a provider, and retry clears only that failure.
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  await page.goto(`${base}/tests/qa.html?count=2&explorer=full&refresh=fail-once`);
  await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
  await page.getByRole('button', { name: 'Explore models', exact: true }).click();
  const explorer = page.getByRole('dialog', { name: 'Model Explorer', exact: true });
  await explorer.getByRole('alert').first().waitFor();
  assert.equal(await explorer.getByRole('alert').count(), 2);
  await explorer.getByRole('button', { name: 'Refresh OpenRouter models' }).click();
  assert.equal(await explorer.getByRole('alert').count(), 1);
  await explorer.getByRole('button', { name: 'Refresh OpenAI Direct models' }).click();
  assert.equal(await explorer.getByRole('alert').count(), 0);
  await page.close();
  await writeFile(`${output}/results.json`, JSON.stringify(results, null, 2));
  console.log(`Passed Model Explorer acceptance in ${results.length} theme/viewport combinations.`);
} finally {
  await browser.close();
}
