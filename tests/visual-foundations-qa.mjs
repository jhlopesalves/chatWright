/** Offline presentation acceptance against `pnpm dev`. No native data or providers.
 * PLAYWRIGHT_MODULE=/path/to/playwright/index.mjs node tests/visual-foundations-qa.mjs
 * Geometry/state assertions deliberately avoid raster-based snapshot thresholds.
 */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/visual-foundations');
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = [];
const errors = [];
const external = [];
let currentPage;

async function load(context, query) {
  const page = await context.newPage();
  currentPage = page;
  page.on('pageerror', (error) => errors.push(String(error)));
  await page.route('**/*', (route) => {
    const url = route.request().url();
    if (url.startsWith(base) || url.startsWith('blob:') || url.startsWith('data:'))
      return route.continue();
    external.push(url);
    return route.abort();
  });
  await page.goto(`${base}/tests/qa.html?${query}`);
  await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
  await page.evaluate(() => document.fonts.ready);
  return page;
}
async function shot(page, name) {
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
  await page.screenshot({ path: resolve(output, `${name}.png`), animations: 'disabled' });
}
async function bounds(page, selectors) {
  const { width, height } = page.viewportSize();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  for (const selector of selectors) {
    for (const node of await page.locator(selector).all()) {
      if (!(await node.isVisible())) continue;
      const box = await node.boundingBox();
      assert.ok(
        box.x >= -1 && box.x + box.width <= width + 1,
        `${selector}: ${JSON.stringify(box)}`,
      );
      assert.ok(
        box.y >= -1 && box.y + box.height <= height + 1,
        `${selector}: ${JSON.stringify(box)}`,
      );
      assert.ok(await node.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), selector);
    }
  }
}
async function nav(page) {
  if (page.viewportSize().width <= 700)
    await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
}
async function closeNav(page) {
  if (page.viewportSize().width <= 700)
    await page
      .locator('.navigation')
      .getByRole('button', { name: 'Close navigation', exact: true })
      .click();
}
async function frame(page) {
  const data = {};
  for (const selector of ['.settings-dialog', '.settings-dialog > header', '.settings-nav'])
    data[selector] = await page.locator(selector).boundingBox();
  return data;
}
function sameFrame(before, after) {
  for (const selector of Object.keys(before)) {
    for (const key of ['x', 'y', 'width', 'height']) {
      // The top, header and category origin stay fixed; section height is intrinsic.
      if (key === 'height' && selector !== '.settings-dialog > header') continue;
      assert.ok(
        Math.abs(before[selector][key] - after[selector][key]) < 1,
        `${selector} ${key}: ${before[selector][key]} -> ${after[selector][key]}`,
      );
    }
  }
}
async function focused(locator) {
  assert.ok(await locator.evaluate((el) => el === document.activeElement));
}
async function visibleFocus(locator) {
  assert.ok(
    await locator.evaluate((el) => {
      const style = getComputedStyle(el);
      return (
        el.matches(':focus-visible') &&
        style.outlineStyle !== 'none' &&
        parseFloat(style.outlineWidth) >= 2
      );
    }),
  );
}
async function menus(page) {
  const picker = page.locator('.model-trigger');
  await picker.click();
  const search = page.getByRole('textbox', { name: 'Search models' });
  await focused(search);
  await bounds(page, ['.model-popover', '.model-results']);
  if (page.viewportSize().width > 700) {
    const pane = await page.locator('.chat-area').boundingBox();
    const menu = await page.locator('.model-popover').boundingBox();
    assert.ok(menu.x >= pane.x && menu.x + menu.width <= pane.x + pane.width + 1);
  }
  await search.fill('fixture-model-0');
  assert.equal(await page.locator('.model-results .model-choice').count(), 1);
  await page.keyboard.press('ArrowDown');
  await visibleFocus(page.locator('.model-results .model-choice').first());
  await page.keyboard.press('Escape');
  await focused(picker);
  const add = page.getByRole('button', { name: 'Add files or choose a mode' });
  await add.click();
  await bounds(page, ['.capability-menu']);
  assert.equal(await page.locator('.capability-menu [role="group"]').count(), 3);
  await page.keyboard.press('End');
  await focused(page.getByRole('menuitemcheckbox', { name: /^Web/ }));
  await visibleFocus(page.getByRole('menuitemcheckbox', { name: /^Web/ }));
  await page.keyboard.press('Home');
  await focused(page.getByRole('menuitem', { name: /^Add files/ }));
  await page.keyboard.press('Escape');
  await focused(add);
}

try {
  for (const theme of ['light', 'dark']) {
    for (const [width, height] of [
      [1600, 1000],
      [1366, 768],
      [1024, 768],
      [900, 700],
      [700, 844],
      [390, 844],
      [320, 640],
      [844, 390],
    ]) {
      const prefix = `${theme}-${width}x${height}`;
      console.log(prefix);
      const context = await browser.newContext({
        viewport: { width, height },
        reducedMotion: 'reduce',
        hasTouch: width <= 700,
        isMobile: width <= 700,
        timezoneId: 'America/Sao_Paulo',
      });
      const page = await load(
        context,
        `count=2&navigation=history&usage=long&catalogue=full&labels=long&theme=${theme}`,
      );
      await bounds(page, ['.chat-header', '.composer', '.chat-scroll']);
      await nav(page);
      await page.getByRole('button', { name: 'Settings', exact: true }).click();
      const original = await frame(page);
      for (const name of [
        'Appearance',
        'Providers',
        'Web',
        'Instructions',
        'Data & history',
        'Budget',
      ]) {
        await page.locator('.settings-nav').getByRole('button', { name, exact: true }).click();
        assert.equal(await page.locator('.settings-content').getAttribute('aria-label'), name);
        sameFrame(original, await frame(page));
        await bounds(page, ['.settings-dialog', '.settings-dialog .dialog-body', '.settings-nav']);
      }
      await page.getByRole('button', { name: 'Providers', exact: true }).click();
      await page.locator('.settings-content').evaluate((el) => (el.scrollTop = el.scrollHeight));
      if (height > 540) sameFrame(original, await frame(page));
      await page.getByRole('button', { name: 'Web', exact: true }).click();
      await page.getByRole('button', { name: 'Advanced', exact: true }).click();
      sameFrame(original, await frame(page));
      await page.getByRole('button', { name: 'Instructions', exact: true }).click();
      await page
        .getByRole('textbox', { name: 'Global personal instructions' })
        .fill('Retain this draft.');
      sameFrame(original, await frame(page));
      await bounds(page, ['.settings-dialog', '.settings-dialog > footer']);
      if (width <= 700) {
        assert.ok(
          (await page.getByRole('button', { name: 'Save changes', exact: true }).boundingBox())
            .height >= 44,
        );
      }
      await page.keyboard.press('Escape');
      await focused(page.getByRole('button', { name: 'Keep editing', exact: true }));
      await page.keyboard.press('Escape');
      assert.equal(
        await page.getByRole('textbox', { name: 'Global personal instructions' }).inputValue(),
        'Retain this draft.',
      );
      await page.getByRole('button', { name: 'Appearance', exact: true }).click();
      const appearance = page.getByRole('button', { name: 'Appearance', exact: true });
      await appearance.focus();
      await page.keyboard.press('Tab');
      await visibleFocus(page.getByRole('button', { name: 'Providers', exact: true }));
      assert.equal(await appearance.getAttribute('aria-pressed'), 'true');
      assert.ok(
        await appearance.evaluate(
          (el) => getComputedStyle(el).backgroundColor !== 'rgba(0, 0, 0, 0)',
        ),
      );
      await shot(page, `${prefix}-settings-focus`);
      await page.getByRole('combobox', { name: 'Chat content width' }).click();
      await bounds(page, ['.select-listbox']);
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Close', exact: true }).click();
      await page.getByRole('button', { name: 'Discard changes', exact: true }).click();
      await focused(page.getByRole('button', { name: 'Settings', exact: true }));

      await page.getByRole('button', { name: 'Usage', exact: true }).click();
      const header = await page.locator('.usage-dialog > header').boundingBox();
      assert.equal(
        await page.getByRole('region', { name: 'Input tokens', exact: true }).locator('dt').count(),
        2,
      );
      assert.equal(
        await page
          .getByRole('region', { name: 'Output tokens', exact: true })
          .locator('dt')
          .count(),
        1,
      );
      const body = page.locator('.usage-dialog .dialog-body');
      assert.ok(await body.evaluate((el) => el.scrollHeight > el.clientHeight));
      assert.ok(
        await page
          .locator('.cost-bar .estimated')
          .first()
          .evaluate((el) =>
            getComputedStyle(el).backgroundImage.includes('repeating-linear-gradient'),
          ),
      );
      await bounds(page, ['.usage-dialog', '.usage-dialog .dialog-body']);
      // Metric groups may extend below the body viewport; their scroll owner must contain them.
      assert.ok(
        await page
          .locator('.usage-token-group')
          .evaluateAll((nodes) => nodes.every((el) => el.scrollWidth <= el.clientWidth + 1)),
      );
      await shot(page, `${prefix}-usage`);
      await body.evaluate((el) => (el.scrollTop = el.scrollHeight));
      assert.deepEqual(await page.locator('.usage-dialog > header').boundingBox(), header);
      await page.locator('.usage-models > .hint').scrollIntoViewIfNeeded();
      await shot(page, `${prefix}-usage-bottom`);
      await page.keyboard.press('Escape');
      await focused(page.getByRole('button', { name: 'Usage', exact: true }));
      const selected = page.locator('#recent-nav [aria-current="page"]');
      await selected.focus();
      await page.keyboard.press('Tab');
      await focused(selected.locator('..').getByRole('button', { name: /^Actions for/ }));
      await page.keyboard.press('Enter');
      await focused(page.getByRole('menuitem', { name: 'Rename', exact: true }));
      await page.keyboard.press('Escape');
      await closeNav(page);
      await menus(page);
      await page.locator('.model-trigger').click();
      await shot(page, `${prefix}-picker`);
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Add files or choose a mode' }).click();
      await shot(page, `${prefix}-add`);
      await page.keyboard.press('Escape');
      results.push({ theme, width, height, settings: original });
      await context.close();
    }

    // Inspect the same host shell with an independently styled, executed document.
    for (const [width, height] of [
      [1600, 1000],
      [1280, 800],
      [1024, 768],
      [390, 844],
      [320, 640],
    ]) {
      const context = await browser.newContext({
        viewport: { width, height },
        reducedMotion: 'reduce',
      });
      const page = await load(context, `count=4&batch=a&catalogue=full&theme=${theme}`);
      const action = page.locator('.artifact-open-action').first();
      await page.locator('.message.assistant').first().hover();
      await action.click();
      assert.equal(await page.locator('iframe[title="Artifact preview"]').count(), 0);
      await bounds(page, ['.artifact-panel', '.artifact-heading', '.artifact-toolbar']);
      await shot(page, `${theme}-${width}-artifact-empty`);
      if (width >= 1280) await menus(page);
      await page.getByRole('tab', { name: 'Code', exact: true }).click();
      await page
        .getByRole('textbox', { name: 'Artifact HTML source' })
        .fill('<h1>Edited source</h1>');
      assert.equal(await page.locator('iframe[title="Artifact preview"]').count(), 0);
      await page.getByRole('button', { name: 'Reset', exact: true }).click();
      assert.equal(await page.locator('iframe[title="Artifact preview"]').count(), 0);
      await page.getByRole('tab', { name: 'Preview', exact: true }).click();
      await page.getByRole('button', { name: 'Run', exact: true }).click();
      assert.equal(await page.locator('iframe').getAttribute('sandbox'), 'allow-scripts');
      const preview = page.frameLocator('iframe[title="Artifact preview"]');
      await preview.getByRole('heading', { name: 'Counter', exact: true }).waitFor();
      await preview.getByRole('button', { name: 'Increment', exact: true }).click();
      assert.equal(await preview.locator('output').innerText(), '1');
      await shot(page, `${theme}-${width}-artifact-run`);
      await page.getByRole('tab', { name: 'Console', exact: true }).click();
      await page.getByRole('list', { name: 'Artifact console entries' }).waitFor();
      await page.getByRole('button', { name: 'Reset', exact: true }).click();
      assert.equal(await page.locator('iframe[title="Artifact preview"]').count(), 0);
      await page.getByRole('button', { name: 'Close Artifact', exact: true }).click();
      await focused(action);
      results.push({ theme, width, height, artifactRunBoundary: true });
      await context.close();
    }

    const context = await browser.newContext({
      viewport: { width: 1920, height: 1080 },
      reducedMotion: 'reduce',
    });
    const page = await load(context, `count=2&theme=${theme}`);
    for (const [label, measure] of [
      ['Compact', 700],
      ['Comfortable', 790],
      ['Wide', 1040],
    ]) {
      for (const [size, fontSize] of [
        ['Small', 15],
        ['Default', 16],
        ['Large', 18],
      ]) {
        await page.getByRole('button', { name: 'Settings', exact: true }).click();
        await page.getByRole('combobox', { name: 'Chat content width' }).click();
        await page.getByRole('option', { name: label, exact: true }).click();
        await page.getByRole('combobox', { name: 'Chat text size' }).click();
        await page.getByRole('option', { name: size, exact: true }).click();
        await page.keyboard.press('Escape');
        const text = page.locator('.message.assistant .markdown');
        assert.ok(Math.abs((await text.boundingBox()).width - measure) < 1);
        assert.equal(
          await text.evaluate((el) => parseFloat(getComputedStyle(el).fontSize)),
          fontSize,
        );
        await bounds(page, ['.chat-scroll', '.composer']);
      }
    }
    await shot(page, `${theme}-wide-large-reading`);
    results.push({ theme, readingPreferences: 'all nine width/text combinations' });
    await context.close();
  }
  assert.deepEqual(errors, []);
  assert.deepEqual(external, []);
  await writeFile(
    resolve(output, 'results.json'),
    JSON.stringify({ results, errors, external }, null, 2),
  );
  console.log(
    `Passed ${results.length} presentation scenarios; no external requests or page errors.`,
  );
} catch (error) {
  if (currentPage && !currentPage.isClosed()) await shot(currentPage, 'failure');
  throw error;
} finally {
  await browser.close();
}
