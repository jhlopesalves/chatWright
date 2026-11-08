/** Real application rendering through the existing offline Svelte fixture. */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/branding/browser');
const iconProofs = resolve(
  process.env.QA_ICON_PROOFS || '.internal/test-results/branding/icons.html',
);
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = [];
const errors = [];
const remote = [];
/** WCAG relative luminance, applied to the browser's resolved sRGB colours. */
function contrast(first, second) {
  const luminance = (colour) => {
    const channels = colour
      .match(/[\d.]+/g)
      .slice(0, 3)
      .map(Number)
      .map((value) => {
        const channel = value / 255;
        return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
      });
    return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
  };
  const values = [luminance(first), luminance(second)].sort((a, b) => b - a);
  return (values[0] + 0.05) / (values[1] + 0.05);
}
async function colours(locator) {
  return locator.evaluate((element) => {
    const style = getComputedStyle(element);
    return { ink: style.color, background: style.backgroundColor, outline: style.outlineColor };
  });
}
async function checkText(locator) {
  const resolved = await colours(locator);
  const ratio = contrast(resolved.ink, resolved.background);
  assert(ratio >= 4.5, `${await locator.getAttribute('class')}: ${ratio.toFixed(2)}:1`);
  return Number(ratio.toFixed(2));
}
async function shot(page, name) {
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
  await page.screenshot({ path: `${output}/${name}.png`, animations: 'disabled' });
}
try {
  for (const theme of ['light', 'dark']) {
    for (const width of [1440, 1024, 900, 850, 701, 700, 390, 320]) {
      const context = await browser.newContext({
        viewport: { width, height: 900 },
        deviceScaleFactor: 1,
      });
      const page = await context.newPage();
      page.on('pageerror', (error) => errors.push(String(error)));
      await page.route('**/*', (route) => {
        if (route.request().url().startsWith(base) || route.request().url().startsWith('data:'))
          return route.continue();
        remote.push(route.request().url());
        return route.abort();
      });
      await page.goto(`${base}/tests/qa.html?navigation=populated&count=2&theme=${theme}`);
      await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
      await page.evaluate(() => document.fonts.ready);
      if (width <= 700)
        await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
      const heading = page.getByRole('heading', { name: 'ChatWright', exact: true });
      assert(await heading.isVisible());
      const geometry = await heading.evaluate((element) => ({
        width: element.clientWidth,
        scroll: element.scrollWidth,
        headerHeight: element.closest('.nav-head').getBoundingClientRect().height,
      }));
      assert(geometry.scroll <= geometry.width + 1, `${theme}/${width}: title overflow`);
      assert.equal(geometry.headerHeight, 68);
      const mark = heading.locator('img');
      assert(await mark.evaluate((image) => image.complete && image.naturalWidth > 0));
      assert.equal(await mark.getAttribute('alt'), '');
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width);
      assert.equal(
        await page.evaluate(
          () => JSON.parse(localStorage.getItem('personal-chat-appearance-v1')).theme,
        ),
        theme,
      );
      await page.screenshot({ path: `${output}/${theme}-${width}.png`, animations: 'disabled' });
      if (width > 700) {
        // Existing focus restoration applies when a navigation toggle owns focus.
        await page.getByRole('button', { name: 'Collapse sidebar' }).focus();
        await page.keyboard.press('Control+b');
        assert.equal(
          await page.evaluate(() => localStorage.getItem('personal-chat-sidebar-collapsed')),
          'true',
        );
        await page.keyboard.press('Control+b');
        await page.waitForFunction(
          () => document.activeElement?.getAttribute('aria-label') === 'Collapse sidebar',
        );
        assert(
          await page
            .getByRole('button', { name: 'Collapse sidebar' })
            .evaluate((element) => element === document.activeElement),
        );
      }
      results.push({
        theme,
        width,
        headerHeight: geometry.headerHeight,
        titleFits: true,
        legacyAppearanceKey: true,
      });
      await context.close();
    }
  }
  // Check actual controls, rather than inferring accessibility from token names.
  for (const theme of ['light', 'dark']) {
    for (const width of [1440, 390]) {
      const context = await browser.newContext({
        viewport: { width, height: 900 },
        reducedMotion: 'reduce',
        hasTouch: width === 390,
      });
      const page = await context.newPage();
      page.on('pageerror', (error) => errors.push(String(error)));
      await page.route('**/*', (route) => {
        if (route.request().url().startsWith(base) || /^(blob:|data:)/.test(route.request().url()))
          return route.continue();
        remote.push(route.request().url());
        return route.abort();
      });
      await page.goto(
        `${base}/tests/qa.html?count=2&navigation=history&usage=short&theme=${theme}`,
      );
      await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
      await page.evaluate(() => document.fonts.ready);
      const ratios = {};
      const send = page.getByRole('button', { name: 'Send', exact: true });
      assert(await send.isDisabled());
      const disabled = await colours(send);
      await page
        .getByRole('textbox', { name: 'Message', exact: true })
        .fill('Offline brand acceptance');
      await page.mouse.move(0, 0);
      ratios.primary = await checkText(send);
      assert.notEqual(disabled.background, (await colours(send)).background);
      await send.hover();
      ratios.primaryHover = await checkText(send);
      await page.keyboard.press('Tab');
      await send.focus();
      const focus = await colours(send);
      const canvas = await colours(page.locator('.chat-area'));
      ratios.focus = Number(contrast(focus.outline, canvas.background).toFixed(2));
      assert(ratios.focus >= 3);
      assert(
        await send.evaluate(
          (element) =>
            element.matches(':focus-visible') &&
            parseFloat(getComputedStyle(element).outlineWidth) >= 2,
        ),
      );
      await page.mouse.move(0, 0);
      if (width <= 700)
        await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
      ratios.newChat = await checkText(page.getByRole('button', { name: 'New chat', exact: true }));
      ratios.navigation = await checkText(page.locator('#recent-nav [aria-current="page"]'));
      await page.getByRole('button', { name: 'Settings', exact: true }).click();
      ratios.settings = await checkText(page.locator('.settings-nav [aria-pressed="true"]'));
      await shot(page, `${theme}-${width}-settings`);
      await page.getByRole('combobox', { name: 'Theme', exact: true }).click();
      ratios.option = await checkText(
        page.getByRole('option', { name: theme === 'light' ? 'Light' : 'Dark', exact: true }),
      );
      await page.keyboard.press('Escape');
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Usage', exact: true }).click();
      ratios.usage = await checkText(page.locator('.scope-switch [aria-pressed="true"]'));
      const hatch = await page
        .locator('.cost-bar .estimated')
        .first()
        .evaluate((element) => getComputedStyle(element).backgroundImage);
      assert(hatch.includes('repeating-linear-gradient'));
      const reported = await page
        .locator('.cost-bar .reported')
        .first()
        .evaluate((element) => getComputedStyle(element).backgroundColor);
      assert.equal(reported, (await colours(send)).background);
      await page
        .locator('.usage-dialog .dialog-body')
        .evaluate((element) => (element.scrollTop = element.scrollHeight));
      await shot(page, `${theme}-${width}-costs`);
      await page.keyboard.press('Escape');
      if (width <= 700)
        await page
          .locator('.navigation')
          .getByRole('button', { name: 'Close navigation', exact: true })
          .click();
      await page.locator('.model-trigger').click();
      ratios.model = await checkText(page.locator('.model-results button.chosen'));
      await shot(page, `${theme}-${width}-model-selected`);
      await page.keyboard.press('Escape');
      const add = page.getByRole('button', { name: 'Add files or choose a mode' });
      for (const mode of ['Study', 'Visual']) {
        await add.click();
        await page.getByRole('menuitemcheckbox', { name: new RegExp(`^${mode}`) }).click();
      }
      for (const chip of await page.locator('.composer-chip').all()) await checkText(chip);
      await add.click();
      for (const selected of await page.locator('.capability-menu [aria-checked="true"]').all())
        await checkText(selected);
      await shot(page, `${theme}-${width}-add-selected`);
      await page.keyboard.press('Escape');
      await send.click();
      const stop = page.getByRole('button', { name: 'Stop', exact: true });
      await stop.waitFor();
      await page.mouse.move(0, 0);
      ratios.stop = await checkText(stop);
      await shot(page, `${theme}-${width}-stop`);
      await stop.click();
      await send.waitFor();
      assert(await send.isDisabled());
      results.push({
        theme,
        width,
        controlContrast: ratios,
        disabledAndStop: true,
        selectedModes: true,
        estimatedHatching: true,
      });
      await context.close();
    }
    // System appearance must use the same accessible palette as explicit choice.
    const context = await browser.newContext({ colorScheme: theme });
    const page = await context.newPage();
    await page.goto(`${base}/tests/qa.html?count=2&theme=system`);
    await page.getByRole('textbox', { name: 'Message', exact: true }).fill('System appearance');
    await page.waitForFunction(
      (expected) =>
        getComputedStyle(document.querySelector('.send-button')).backgroundColor === expected,
      theme === 'light' ? 'rgb(1, 108, 214)' : 'rgb(120, 183, 255)',
    );
    const colour = (await colours(page.getByRole('button', { name: 'Send', exact: true })))
      .background;
    assert.equal(colour, theme === 'light' ? 'rgb(1, 108, 214)' : 'rgb(120, 183, 255)');
    await context.close();
  }
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.goto(`${base}/tests/qa.html?navigation=empty&theme=light`);
  await page.getByRole('heading', { name: 'ChatWright', level: 2 }).waitFor();
  await page.screenshot({ path: `${output}/welcome.png` });
  await page.goto(pathToFileURL(iconProofs).href);
  await page.screenshot({ path: `${output}/production-icon-sizes.png`, fullPage: true });
} finally {
  await browser.close();
}
assert.deepEqual(errors, []);
assert.deepEqual(remote, []);
await writeFile(
  `${output}/results.json`,
  JSON.stringify({ status: 'passed', cases: results, errors, remoteRequests: remote }, null, 2) +
    '\n',
);
console.log(`Passed ${results.length} light/dark responsive brand checks; header remains 68px.`);
