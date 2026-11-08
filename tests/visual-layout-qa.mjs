/** Offline browser layout acceptance. Reuses an installed Playwright module;
 * PLAYWRIGHT_MODULE may point to its index.mjs without adding a dependency.
 * Run against the existing Vite server: node tests/visual-layout-qa.mjs
 */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const baseUrl = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/visual-layout');
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = [];

async function settle(page) {
  await page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
}

async function align(page, surface) {
  await page.locator('.chat-scroll').dispatchEvent('wheel', { deltaY: 1 });
  await surface.scrollIntoViewIfNeeded();
  await surface
    .locator('svg, .comparison-panel, .learning-activity, .native-timeline')
    .first()
    .waitFor();
  await settle(page);
  await surface.evaluate((el) => {
    const scroll = el.closest('.chat-scroll');
    scroll.scrollTop += el.getBoundingClientRect().top - scroll.getBoundingClientRect().top - 12;
  });
  await settle(page);
}

async function geometry(surface) {
  return surface.evaluate((el) => {
    const rect = (selector) => el.querySelector(selector)?.getBoundingClientRect().toJSON();
    const viewport = el.querySelector(
      '.state-board-viewport, .diagram-viewport, .sequence-viewport, .chart-viewport',
    );
    const chat = el.closest('.chat-scroll');
    return {
      width: el.getBoundingClientRect().width,
      reading: el.closest('.message').querySelector('.markdown').getBoundingClientRect().width,
      viewport: viewport && {
        clientHeight: viewport.clientHeight,
        scrollHeight: viewport.scrollHeight,
        clientWidth: viewport.clientWidth,
        scrollWidth: viewport.scrollWidth,
        tabIndex: viewport.tabIndex,
        scrollTop: viewport.scrollTop,
      },
      board: rect('svg'),
      step: rect('.explainer-step'),
      controls: rect('.explainer-controls'),
      chat: {
        clientHeight: chat.clientHeight,
        scrollHeight: chat.scrollHeight,
        clientWidth: chat.clientWidth,
        scrollWidth: chat.scrollWidth,
      },
    };
  });
}

function noLocalVerticalOverflow(metrics) {
  if (metrics.viewport) {
    assert.equal(
      metrics.viewport.scrollHeight,
      metrics.viewport.clientHeight,
      JSON.stringify(metrics),
    );
    assert.equal(metrics.viewport.scrollTop, 0);
    assert.equal(
      metrics.viewport.tabIndex,
      metrics.viewport.scrollWidth > metrics.viewport.clientWidth ? 0 : -1,
    );
  }
  assert.equal(metrics.chat.scrollWidth, metrics.chat.clientWidth, JSON.stringify(metrics));
}

try {
  for (const theme of ['light', 'dark']) {
    for (const [width, height] of [
      [1600, 1000],
      [1366, 768],
      [900, 900],
      [700, 844],
      [390, 844],
      [320, 640],
    ]) {
      console.log(`${theme}: ${width}x${height}`);
      const context = await browser.newContext({
        viewport: { width, height },
        hasTouch: width <= 700,
        isMobile: width <= 700,
        timezoneId: 'America/Sao_Paulo',
      });
      const page = await context.newPage();
      const errors = [],
        external = [];
      page.on('pageerror', (error) => errors.push(String(error)));
      await page.route('**/*', (route) => {
        if (new URL(route.request().url()).origin === new URL(baseUrl).origin)
          return route.continue();
        external.push(route.request().url());
        return route.abort();
      });
      await page.goto(`${baseUrl}/tests/qa.html?batch=layout&theme=${theme}`);
      await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
      await page.evaluate(() => document.fonts.ready);
      const surfaces = page.locator('.message-surface');
      assert.equal(await surfaces.count(), 14);
      // Initial history must still defer distant surfaces, rather than mount every SVG.
      assert.ok((await page.locator('.surface-deferred').count()) > 0);
      const board = surfaces.nth(0);
      await align(page, board);
      const metrics = await geometry(board);
      noLocalVerticalOverflow(metrics);
      assert.ok(metrics.chat.scrollHeight > metrics.chat.clientHeight);
      assert.ok(metrics.board.height > 460);
      assert.ok(metrics.step.top >= metrics.board.bottom);
      assert.ok(metrics.controls.top >= metrics.step.bottom);
      if (width >= 1366) {
        assert.equal(metrics.viewport.scrollWidth, metrics.viewport.clientWidth);
        assert.ok(metrics.width > metrics.reading + 200);
        assert.equal(metrics.reading, 790);
      } else assert.ok(metrics.viewport.scrollWidth > metrics.viewport.clientWidth);
      assert.ok((await page.locator('.navigation').isVisible()) || width <= 700);
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      const prefix = `${theme}-${width}`;
      const label =
        width === 1600
          ? 'kmeans-wide-1600'
          : width === 390
            ? 'kmeans-mobile-390'
            : `kmeans-${width}`;
      await page.screenshot({ path: `${output}/${prefix}-${label}.png`, animations: 'disabled' });

      if (width === 390) {
        const viewport = board.locator('.state-board-viewport');
        const bounds = await viewport.boundingBox();
        const chatTop = await page.locator('.chat-scroll').evaluate((el) => el.scrollTop);
        const cdp = await context.newCDPSession(page);
        const touch = (x) => ({ x, y: bounds.y + 100, id: 0 });
        await cdp.send('Input.dispatchTouchEvent', {
          type: 'touchStart',
          touchPoints: [touch(280)],
        });
        for (let x = 260; x >= 80; x -= 20) {
          await cdp.send('Input.dispatchTouchEvent', {
            type: 'touchMove',
            touchPoints: [touch(x)],
          });
        }
        await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
        await page.waitForFunction(
          () => document.querySelector('.state-board-viewport').scrollLeft > 10,
        );
        assert.ok(
          Math.abs((await page.locator('.chat-scroll').evaluate((el) => el.scrollTop)) - chatTop) <=
            1,
        );
        await page.screenshot({
          path: `${output}/${prefix}-kmeans-touch-pan.png`,
          animations: 'disabled',
        });
        await cdp.detach();
        // Finish touch inertia before switching Chromium to mouse-wheel input.
        await page.waitForTimeout(1000);
      }

      // A real vertical wheel over the SVG must scroll the conversation naturally.
      const chat = page.locator('.chat-scroll');
      const start = await chat.evaluate((el) => el.scrollTop);
      await page.mouse.move(
        metrics.viewport.clientWidth > 400 ? metrics.board.left + 100 : metrics.board.left + 40,
        Math.min(height - 200, metrics.board.top + 150),
      );
      await page.mouse.wheel(0, 240);
      await page.waitForFunction(
        (before) => document.querySelector('.chat-scroll').scrollTop > before + 100,
        start,
      );
      noLocalVerticalOverflow(await geometry(board));

      const next = board.getByRole('button', { name: 'Next', exact: true });
      await next.scrollIntoViewIfNeeded();
      await next.focus();
      await settle(page);
      const top = await chat.evaluate((el) => el.scrollTop);
      for (let step = 1; step < 8; step++) {
        await page.keyboard.press('Enter');
        await page.waitForFunction(
          (n) =>
            document
              .querySelector('.explainer-step-count')
              .textContent.includes(`Step ${n + 1} of 8`),
          step,
        );
        noLocalVerticalOverflow(await geometry(board));
        assert.equal((await geometry(board)).board.height, metrics.board.height);
        assert.ok(Math.abs((await chat.evaluate((el) => el.scrollTop)) - top) <= 1);
      }
      await page.screenshot({
        path: `${output}/${prefix}-kmeans-controls.png`,
        animations: 'disabled',
      });
      await board.getByRole('button', { name: 'Reset', exact: true }).click();
      const play = board.getByRole('button', { name: 'Play', exact: true });
      await play.focus();
      const playTop = await chat.evaluate((el) => el.scrollTop);
      await page.keyboard.press('Enter');
      await page.waitForFunction(() =>
        document.querySelector('.explainer-step-count').textContent.includes('Step 2 of 8'),
      );
      assert.ok(Math.abs((await chat.evaluate((el) => el.scrollTop)) - playTop) <= 1);
      assert.ok(
        await board.locator('.explainer-play').evaluate((el) => el === document.activeElement),
      );
      await board.getByRole('button', { name: 'Pause', exact: true }).click();

      const names = [
        'tall-hierarchy',
        'rust-sequence-wide',
        'ownership-wide',
        'comparison-wide',
        'bar',
        'line',
        'scatter-wide',
        'pie',
        'flow-wide',
        'hierarchy',
        'timeline',
        'short-text',
        'multiple-choice',
      ];
      const surfaceMetrics = [];
      for (let i = 1; i < 14; i++) {
        const surface = surfaces.nth(i);
        await align(page, surface);
        const item = await geometry(surface);
        noLocalVerticalOverflow(item);
        if (i === 1) {
          assert.ok(item.board.height > 440);
          if (width === 1600) assert.ok(item.width > item.reading + 200);
        }
        if ([5, 8, 11, 12, 13].includes(i)) assert.ok(item.width <= 790);
        if (width === 1600)
          await page.screenshot({
            path: `${output}/${theme}-${names[i - 1]}.png`,
            animations: 'disabled',
          });
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
        surfaceMetrics.push({ name: names[i - 1], ...item });
      }
      assert.deepEqual(errors, []);
      assert.deepEqual(external, []);
      results.push({ theme, width, height, kmeans: metrics, surfaces: surfaceMetrics });
      await context.close();
    }
  }

  // Preference changes keep the composer and user bubble on the reading column.
  const page = await browser.newPage({ viewport: { width: 1600, height: 1400 } });
  await page.goto(`${baseUrl}/tests/qa.html?batch=layout&theme=light`);
  const board = page.locator('.message-surface').first();
  await align(page, board);
  await page.screenshot({
    path: `${output}/kmeans-wide-1600-complete.png`,
    animations: 'disabled',
  });
  for (const [preference, reading] of [
    ['compact', 700],
    ['default', 790],
    ['wide', 1040],
  ]) {
    await page.evaluate(
      (value) => (document.documentElement.dataset.chatWidth = value),
      preference,
    );
    await settle(page);
    const metrics = await geometry(board);
    assert.equal(metrics.reading, reading);
    assert.equal(metrics.width, 1180);
    const alignment = await page.evaluate(() => {
      const user = document.querySelector('.message.user').getBoundingClientRect();
      const prose = document
        .querySelector('.message.assistant > .markdown')
        .getBoundingClientRect();
      const composer = document.querySelector('.composer').getBoundingClientRect();
      return {
        userRight: user.right,
        proseRight: prose.right,
        composerWidth: composer.width,
        centre: (composer.left + composer.right - prose.left - prose.right) / 2,
      };
    });
    assert.ok(Math.abs(alignment.userRight - alignment.proseRight) <= 1);
    assert.equal(alignment.composerWidth, reading);
    assert.ok(Math.abs(alignment.centre) <= 1);
  }
  await page.setViewportSize({ width: 900, height: 900 });
  await page.waitForFunction(() => document.querySelector('.state-board-viewport').tabIndex === 0);
  await page.setViewportSize({ width: 1600, height: 1400 });
  await page.waitForFunction(() => document.querySelector('.state-board-viewport').tabIndex === -1);
  await page.close();

  // Long-sequence advancement only pans horizontally; reduced motion is immediate.
  for (const reducedMotion of ['reduce', 'no-preference']) {
    const page = await browser.newPage({ viewport: { width: 390, height: 844 }, reducedMotion });
    await page.goto(`${baseUrl}/tests/qa.html?batch=c1&sequence=long&theme=dark`);
    const surface = page.locator('.message-surface').first();
    await align(page, surface);
    const next = surface.getByRole('button', { name: 'Next', exact: true });
    await next.focus();
    const top = await page.locator('.chat-scroll').evaluate((el) => el.scrollTop);
    await page.keyboard.press('Enter');
    await page.waitForFunction(
      () => document.querySelector('.sequence-viewport').scrollLeft > 1000,
    );
    const viewport = surface.locator('.sequence-viewport');
    const cell = surface.locator('.sequence-cell[data-role="active"]');
    const [v, c] = await Promise.all([viewport.boundingBox(), cell.boundingBox()]);
    assert.ok(c.x >= v.x && c.x + c.width <= v.x + v.width);
    assert.ok(
      Math.abs((await page.locator('.chat-scroll').evaluate((el) => el.scrollTop)) - top) <= 1,
    );
    // At the last step Next becomes disabled and may naturally lose focus.
    // Auto-panning must never move focus into a sequence cell.
    assert.ok(await cell.evaluate((el) => el !== document.activeElement));
    noLocalVerticalOverflow(await geometry(surface));
    await page.close();
  }
  for (const reducedMotion of ['reduce', 'no-preference']) {
    const page = await browser.newPage({ viewport: { width: 390, height: 844 }, reducedMotion });
    await page.goto(`${baseUrl}/tests/qa.html?batch=c1&theme=light`);
    const surface = page.locator('.message-surface').first();
    await align(page, surface);
    await surface.locator('.sequence-viewport').evaluate((el) => {
      el.scrollBehaviours = [];
      const native = el.scrollTo.bind(el);
      el.scrollTo = (options) => {
        el.scrollBehaviours.push(options.behavior);
        native(options);
      };
    });
    const next = surface.getByRole('button', { name: 'Next', exact: true });
    await next.focus();
    for (let i = 0; i < 7; i++) await page.keyboard.press('Enter');
    await page.waitForFunction(() => {
      const viewport = document.querySelector('.sequence-viewport');
      const cell = document
        .querySelector('.sequence-cell[data-item-id="a4"]')
        .getBoundingClientRect();
      return cell.right <= viewport.getBoundingClientRect().right;
    });
    const behaviours = await surface
      .locator('.sequence-viewport')
      .evaluate((el) => el.scrollBehaviours);
    assert.ok(behaviours.length > 0);
    assert.ok(
      behaviours.every(
        (behaviour) => behaviour === (reducedMotion === 'reduce' ? 'instant' : 'smooth'),
      ),
    );
    await page.close();
  }
  await writeFile(`${output}/results.json`, `${JSON.stringify(results, null, 2)}\n`);
  console.log(
    `Passed ${results.length} theme/viewport cases, preferences, wheel, playback, lazy history and sequence checks.`,
  );
} finally {
  await browser.close();
}
