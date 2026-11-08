/** Production visual contracts through the real App and offline native bridge.
 * Run beside `pnpm dev`; PLAYWRIGHT_MODULE may point to an existing installation.
 * All native/provider operations use the synthetic browser fixture.
 */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/chatwright-redesign');
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const errors = [],
  external = [],
  results = [],
  ratios = [];
let currentPage;

function contrast(first, second) {
  const luminance = (channels) => {
    const linear = channels.slice(0, 3).map((value) => {
      const channel = value / 255;
      return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
    });
    return linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722;
  };
  const [high, low] = [luminance(first), luminance(second)].sort((a, b) => b - a);
  return (high + 0.05) / (low + 0.05);
}

/** Resolve transparent ancestors and alpha instead of assuming white or black. */
async function colours(node) {
  return node.evaluate((element) => {
    const rgba = (value) => value.match(/[\d.]+/g).map(Number);
    const composite = (front, back) => {
      const alpha = front[3] ?? 1;
      return front.slice(0, 3).map((value, index) => value * alpha + back[index] * (1 - alpha));
    };
    const background = (start) => {
      const stack = [];
      for (let current = start; current; current = current.parentElement)
        stack.unshift(rgba(getComputedStyle(current).backgroundColor));
      return stack.reduce((back, front) => composite(front, back), [255, 255, 255]);
    };
    const style = getComputedStyle(element),
      bg = background(element);
    return {
      text: composite(rgba(style.color), bg),
      bg,
      outside: background(element.parentElement),
      outline: rgba(style.outlineColor),
      border: rgba(style.borderTopColor),
      focus: element.matches(':focus-visible') && parseFloat(style.outlineWidth) >= 2,
    };
  });
}
async function text(node, label) {
  const { text, bg } = await colours(node);
  const ratio = contrast(text, bg);
  assert.ok(ratio >= 4.5, `${label}: ${ratio}:1 text contrast`);
  ratios.push({ label, kind: 'text', ratio });
}
async function focus(node, label, inset = false) {
  const value = await colours(node);
  assert.ok(value.focus, `${label}: missing keyboard focus`);
  const ratio = contrast(value.outline, inset ? value.bg : value.outside);
  assert.ok(ratio >= 3, `${label}: ${ratio}:1 focus contrast`);
  ratios.push({ label, kind: 'focus', ratio });
}
async function fit(page, selectors) {
  const { width, height } = page.viewportSize();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  for (const selector of selectors) {
    for (const node of await page.locator(selector).all()) {
      if (!(await node.isVisible())) continue;
      const box = await node.boundingBox();
      assert.ok(box.x >= -1 && box.x + box.width <= width + 1, `${selector}: horizontal bounds`);
      assert.ok(box.y >= -1 && box.y + box.height <= height + 1, `${selector}: vertical bounds`);
      assert.ok(
        await node.evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
        `${selector}: overflow`,
      );
    }
  }
}
async function open(context, query) {
  const page = await context.newPage();
  currentPage = page;
  page.on('pageerror', (error) => errors.push(String(error)));
  await page.route('**/*', (route) => {
    if (route.request().url().startsWith(base) || /^(blob:|data:)/.test(route.request().url()))
      return route.continue();
    external.push(route.request().url());
    return route.abort();
  });
  await page.goto(`${base}/tests/qa.html?${query}`);
  await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
  await page.evaluate(() => document.fonts.ready);
  return page;
}
async function shot(page, name) {
  await page.screenshot({ path: resolve(output, `${name}.png`), animations: 'disabled' });
}

try {
  for (const theme of ['light', 'dark']) {
    for (const [width, height] of [
      [1440, 960],
      [1024, 768],
      [390, 844],
      [320, 640],
      [844, 390],
    ]) {
      const context = await browser.newContext({
        viewport: { width, height },
        reducedMotion: 'reduce',
      });
      const page = await open(
        context,
        `count=2&rich=true&navigation=history&catalogue=full&labels=long&usage=short&theme=${theme}`,
      );
      const label = `${theme}/${width}`;
      await fit(page, ['.chat-header', '.composer', '.chat-scroll']);
      const palette = await page.evaluate(() =>
        Object.fromEntries(
          ['.navigation', '.chat-header', '.chat-area'].map((selector) => [
            selector,
            getComputedStyle(document.querySelector(selector)).backgroundColor,
          ]),
        ),
      );
      assert.equal(
        palette['.navigation'],
        theme === 'light' ? 'rgb(34, 43, 54)' : 'rgb(17, 25, 34)',
      );
      assert.notEqual(palette['.navigation'], palette['.chat-header']);
      if (theme === 'light') assert.equal(palette['.chat-header'], 'rgb(255, 255, 255)');
      await text(page.locator('.chat-heading > strong'), `${label} title`);
      await text(page.locator('.message.assistant .markdown p').first(), `${label} prose`);
      await page
        .getByRole('textbox', { name: 'Message', exact: true })
        .fill('Inspect the control hierarchy.');
      await text(page.locator('.send-button'), `${label} Send`);
      const field = await colours(page.locator('.composer'));
      const fieldRatio = contrast(field.border, field.outside);
      assert.ok(fieldRatio >= 3, `${label}: composer boundary ${fieldRatio}`);
      ratios.push({ label: `${label} composer boundary`, kind: 'boundary', ratio: fieldRatio });
      await page.getByRole('textbox', { name: 'Message', exact: true }).focus();
      await page.keyboard.press('Shift+Tab');
      await page.keyboard.press('Tab');
      const composerFocus = await page.locator('.composer').evaluate((element) => ({
        outline: getComputedStyle(element).outlineColor,
        width: getComputedStyle(element).outlineWidth,
      }));
      assert.equal(composerFocus.width, '2px');
      const fontRoles = await page.evaluate(async () => {
        await document.fonts.load('italic 400 16px "Source Sans 3"');
        return {
          faces: [...document.fonts]
            .filter((face) => face.status === 'loaded')
            .map((face) => ({ family: face.family, style: face.style })),
          chrome: getComputedStyle(document.querySelector('.chat-header')).fontFamily,
          reading: getComputedStyle(document.querySelector('.markdown')).fontFamily,
          composing: getComputedStyle(document.querySelector('.composer textarea')).fontFamily,
          code: getComputedStyle(document.querySelector('.markdown pre')).fontFamily,
          math: getComputedStyle(document.querySelector('.katex')).fontFamily,
        };
      });
      assert.ok(fontRoles.chrome.startsWith('Manrope'));
      assert.ok(fontRoles.reading.includes('Source Sans 3'));
      assert.ok(fontRoles.composing.includes('Source Sans 3'));
      assert.ok(fontRoles.code.includes('monospace'));
      assert.ok(fontRoles.math.includes('KaTeX'));
      for (const [family, style] of [
        ['Manrope', 'normal'],
        ['Source Sans 3', 'normal'],
        ['Source Sans 3', 'italic'],
      ])
        assert.ok(
          fontRoles.faces.some(
            (face) => face.family.replaceAll('"', '') === family && face.style === style,
          ),
          `${family} ${style} did not load`,
        );
      // CDP confirms the actual glyph face, beyond a CSS family declaration.
      const cdp = await context.newCDPSession(page);
      await cdp.send('DOM.enable');
      await cdp.send('CSS.enable');
      const { root } = await cdp.send('DOM.getDocument');
      for (const [selector, family] of [
        ['.chat-heading > strong', 'Manrope'],
        ['.message.assistant .markdown p', 'Source Sans 3'],
      ]) {
        const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector });
        const { fonts } = await cdp.send('CSS.getPlatformFontsForNode', { nodeId });
        assert.ok(
          fonts.some(
            (font) =>
              font.familyName.startsWith(family) && font.isCustomFont && font.glyphCount > 0,
          ),
          `${label}: actual ${family} glyphs`,
        );
      }
      if (width === 1440) await shot(page, `${theme}-workspace`);
      if (width <= 700)
        await page.getByRole('button', { name: 'Toggle navigation', exact: true }).click();
      await fit(page, ['.navigation', '.nav-scroll']);
      await text(page.locator('.new-chat'), `${label} New chat`);
      await text(page.locator('.section-head h2').first(), `${label} section`);
      const selected = page.locator('#recent-nav .conversation-nav-item.active');
      await text(selected, `${label} selected conversation`);
      assert.equal(await selected.evaluate((node) => getComputedStyle(node).boxShadow), 'none');
      assert.equal(await selected.locator('.navigation-check').count(), 1);
      const check = await colours(selected.locator('.navigation-check'));
      assert.ok(contrast(check.text, check.bg) >= 3);
      await selected.hover();
      await text(selected, `${label} selected hover`);
      await selected.focus();
      await page.keyboard.press('Tab');
      await page.keyboard.press('Shift+Tab');
      await focus(selected, `${label} conversation focus`, true);
      await page.getByRole('button', { name: 'Settings', exact: true }).click();
      let origin;
      const heights = {};
      for (const name of [
        'Appearance',
        'Providers',
        'Web',
        'Instructions',
        'Data & history',
        'Budget',
      ]) {
        const button = page.locator('.settings-nav').getByRole('button', { name, exact: true });
        await button.click();
        await page.mouse.move(0, 0);
        const frame = await page.locator('.settings-dialog').boundingBox();
        const header = await page.locator('.settings-dialog > header').boundingBox();
        const nav = await page.locator('.settings-nav').boundingBox();
        origin ??= { frame, header, nav };
        assert.equal(frame.y, origin.frame.y);
        assert.deepEqual(header, origin.header);
        assert.equal(nav.y, origin.nav.y);
        heights[name] = frame.height;
        if (name === 'Providers' && (width <= 700 || height < 540)) {
          const scroll = await page.locator('.settings-content').evaluate((element) => {
            element.scrollTop = element.scrollHeight;
            return {
              height: element.clientHeight,
              content: element.scrollHeight,
              top: element.scrollTop,
            };
          });
          assert.ok(
            scroll.content > scroll.height && scroll.top > 0,
            `${label}: long section scroll owner`,
          );
          assert.deepEqual(
            await page.locator('.settings-dialog > header').boundingBox(),
            origin.header,
          );
        }
        await fit(page, ['.settings-dialog', '.settings-nav', '.settings-content']);
        await text(button, `${label} ${name} selected category`);
        assert.equal(await button.locator('.navigation-check').count(), 1);
      }
      if (height >= 768 && width > 700) assert.ok(heights.Providers > heights.Budget + 100);
      await page
        .locator('.settings-nav')
        .getByRole('button', { name: 'Appearance', exact: true })
        .click();
      await page
        .locator('.settings-nav')
        .getByRole('button', { name: 'Budget', exact: true })
        .focus();
      await page.keyboard.press('Shift+Tab');
      await focus(
        page.locator('.settings-nav').getByRole('button', { name: 'Data & history', exact: true }),
        `${label} category focus`,
        true,
      );
      await page.getByRole('combobox', { name: 'Theme', exact: true }).click();
      await fit(page, ['.select-listbox']);
      await text(
        page.getByRole('option', { name: 'Light', exact: true }),
        `${label} select option`,
      );
      await page.keyboard.press('Escape');
      if (width === 1440) await shot(page, `${theme}-settings`);
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Usage', exact: true }).click();
      await fit(page, ['.usage-dialog', '.dialog-body']);
      await text(page.locator('.usage-total'), `${label} accounted cost`);
      if (width === 1440) await shot(page, `${theme}-usage`);
      await page.keyboard.press('Escape');
      if (width <= 700)
        await page
          .locator('.navigation')
          .getByRole('button', { name: 'Close navigation', exact: true })
          .click();
      await page.locator('.model-trigger').click();
      await fit(page, ['.model-popover']);
      await text(page.locator('.model-results button').first(), `${label} model row`);
      if (width === 1440) await shot(page, `${theme}-model-picker`);
      await page.keyboard.press('Escape');
      await page.getByRole('button', { name: 'Add files or choose a mode' }).click();
      await fit(page, ['.capability-menu']);
      await text(page.getByRole('menuitemcheckbox', { name: /^Study/ }), `${label} Study`);
      if (width === 1440 || width === 390) await shot(page, `${theme}-${width}-add`);
      await page.keyboard.press('Escape');
      if (width === 390) await shot(page, `${theme}-narrow`);
      results.push({ theme, width, height, palette, heights, fontRoles });
      await context.close();
    }
    // Exercise independent scroll owners with more content than either pane can show.
    const scrollContext = await browser.newContext({ viewport: { width: 1440, height: 768 } });
    const scrollPage = await open(
      scrollContext,
      `count=20&rich=true&navigation=history&theme=${theme}`,
    );
    const more = scrollPage.locator('.navigation .show-more').first();
    await more.click();
    const chatBefore = await scrollPage
      .locator('.chat-scroll')
      .evaluate((element) => element.scrollTop);
    const navTop = await scrollPage.locator('.nav-scroll').evaluate((element) => {
      element.scrollTop = element.scrollHeight;
      return element.scrollTop;
    });
    assert.ok(navTop > 0);
    assert.equal(
      await scrollPage.locator('.chat-scroll').evaluate((element) => element.scrollTop),
      chatBefore,
    );
    await scrollPage.locator('.chat-scroll').evaluate((element) => {
      element.scrollTop = 0;
    });
    assert.equal(
      await scrollPage.locator('.nav-scroll').evaluate((element) => element.scrollTop),
      navTop,
    );
    await fit(scrollPage, ['.navigation', '.nav-scroll', '.composer']);
    await scrollContext.close();
    for (const scheme of ['light', 'dark']) {
      const context = await browser.newContext({
        viewport: { width: 1440, height: 960 },
        colorScheme: scheme,
      });
      const page = await open(context, 'count=2&theme=system');
      assert.equal(
        await page
          .locator('.chat-header')
          .evaluate((node) => getComputedStyle(node).backgroundColor),
        scheme === 'light' ? 'rgb(255, 255, 255)' : 'rgb(30, 42, 55)',
      );
      await context.close();
    }
  }
  assert.deepEqual(errors, []);
  assert.deepEqual(external, []);
  await writeFile(
    resolve(output, 'results.json'),
    JSON.stringify({ results, ratios, errors, external }, null, 2) + '\n',
  );
  console.log(
    `Passed ${results.length} production redesign configurations and ${ratios.length} measured contrast checks.`,
  );
} catch (error) {
  if (currentPage && !currentPage.isClosed()) await shot(currentPage, 'failure');
  throw error;
} finally {
  await browser.close();
}
