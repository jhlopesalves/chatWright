/** Offline midpoint and interaction acceptance. Run as visual-layout-qa.mjs:
 * PLAYWRIGHT_MODULE=/path/to/playwright/index.mjs node tests/explainer-motion-qa.mjs
 * Uses only synthetic fixtures; blocks external requests and never invokes Tauri. */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/explainer-motion');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = [];
const between = (value) => value > 0 && value < 1;
const opacity = (locator) => locator.evaluate((el) => Number(getComputedStyle(el).opacity));
const frame = (page) =>
  page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
async function settle(surface) {
  await surface.evaluate((el) =>
    Promise.all(el.getAnimations({ subtree: true }).map((a) => a.finished.catch(() => {}))),
  );
  await surface.page().waitForFunction(() => !document.querySelector('.motion-exit'));
}
async function align(surface) {
  await surface
    .page()
    .getByRole('region', { name: 'Conversation history', exact: true })
    .dispatchEvent('wheel', { deltaY: 1 });
  await surface.scrollIntoViewIfNeeded();
  await surface.locator('svg, .comparison-panel').first().waitFor();
  await frame(surface.page());
  await surface.evaluate((el) => {
    const chat = el.closest('.chat-scroll');
    chat.scrollTop += el.getBoundingClientRect().top - chat.getBoundingClientRect().top - 12;
  });
  await frame(surface.page());
}
async function phase(surface, fraction) {
  // Freeze actual browser CSS animations/transitions at reproducible points.
  // Playback is tested separately with a real clock below.
  await surface.evaluate((el, fraction) => {
    for (const animation of el.getAnimations({ subtree: true })) {
      const duration = Number(animation.effect.getTiming().duration);
      animation.pause();
      animation.currentTime = duration * fraction;
    }
  }, fraction);
  await frame(surface.page());
}
async function finish(surface) {
  await surface.evaluate((el) => {
    for (const a of el.getAnimations({ subtree: true })) a.finish();
  });
  await settle(surface);
}
function button(surface, name) {
  return surface.getByRole('button', { name, exact: true });
}
async function jump(surface, index) {
  await surface.getByRole('button', { name: new RegExp(`^Go to step ${index}:`) }).click();
  await settle(surface);
}
try {
  for (const theme of ['light', 'dark']) {
    for (const width of [1600, 390]) {
      const context = await browser.newContext({
        viewport: { width, height: width === 1600 ? 2100 : 844 },
        hasTouch: width === 390,
      });
      const page = await context.newPage();
      const errors = [],
        requests = [];
      page.on('pageerror', (e) => errors.push(e.message));
      await page.route('**/*', (route) => {
        if (!route.request().url().startsWith(base)) {
          requests.push(route.request().url());
          return route.abort();
        }
        return route.continue();
      });
      await page.goto(`${base}/tests/qa.html?batch=layout&theme=${theme}`);
      await page.getByRole('textbox', { name: 'Message', exact: true }).fill('Motion QA draft');
      const surfaces = page.locator('.message-surface');
      const board = surfaces.nth(0),
        sequence = surfaces.nth(2),
        ownership = surfaces.nth(3);
      const shot = async (name) => {
        if (width === 1600) {
          // Keep the camera scroll from placing a board item under the pointer.
          await page.mouse.move(0, 0);
          const camera = name.startsWith('rust')
            ? sequence
            : name.startsWith('ownership')
              ? ownership
              : board;
          const chat = page.locator('.chat-scroll');
          const top = await chat.evaluate((el) => el.scrollTop);
          await align(camera);
          await page.screenshot({ path: `${output}/${theme}-${name}.png` });
          await chat.evaluate((el, value) => {
            el.scrollTop = value;
          }, top);
          await frame(page);
        }
      };
      await align(sequence);
      await jump(sequence, 4);
      const pointer = sequence.locator('.sequence-pointer');
      const pointerNode = await pointer.elementHandle();
      const itemNode = await sequence.locator('[data-item-id="a1"]').elementHandle();
      const transform = () =>
        pointer.evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).m41);
      const start = await transform();
      await shot('rust-iteration-start');
      await button(sequence, 'Next').focus();
      const chatTop = await page.locator('.chat-scroll').evaluate((el) => el.scrollTop);
      await page.keyboard.press('Enter');
      await phase(sequence, 0.5);
      const mid = await transform();
      assert.equal(await pointer.evaluate((el, old) => el === old, pointerNode), true);
      assert.equal(
        await sequence.locator('[data-item-id="a1"]').evaluate((el, old) => el === old, itemNode),
        true,
      );
      assert(between(await opacity(sequence.locator('[data-item-id="a1"] .marker-active'))));
      await shot('rust-iteration-mid-transition');
      await finish(sequence);
      const end = await transform();
      assert(start < mid && mid < end, JSON.stringify({ start, mid, end }));
      assert.equal(await pointer.getAttribute('data-target'), 'a1');
      assert.equal(
        await button(sequence, 'Next').evaluate((el) => el === document.activeElement),
        true,
      );
      assert(
        Math.abs((await page.locator('.chat-scroll').evaluate((el) => el.scrollTop)) - chatTop) <=
          1,
      );
      await shot('rust-iteration-end');
      await button(sequence, 'Reset').click();
      await phase(sequence, 0.5);
      assert(between(await opacity(pointer)));
      await finish(sequence);
      assert.equal(await sequence.locator('.sequence-pointer').count(), 0);
      // Range removal and replacement use one bounded outgoing representation.
      await jump(sequence, 3);
      await button(sequence, 'Next').click();
      await phase(sequence, 0.5);
      assert(between(await opacity(sequence.locator('.sequence-range.motion-exit'))));
      await finish(sequence);

      await align(board);
      const stableItem = board.locator('[data-item-id="current-0"]');
      const stableNode = await stableItem.elementHandle();
      const unchangedEdge = board.locator('.state-connection[data-from="observation-0"]');
      const stableEdge = await unchangedEdge.elementHandle();
      const oldFill = await stableItem
        .locator('.state-item-box')
        .evaluate((el) => getComputedStyle(el).fill);
      const boardHeight = await board.evaluate((el) => el.getBoundingClientRect().height);
      await shot('kmeans-before-transition');
      await button(board, 'Next').focus();
      const top = await page.locator('.chat-scroll').evaluate((el) => el.scrollTop);
      await page.keyboard.press('Enter');
      await phase(board, 0.5);
      const halfFill = await stableItem
        .locator('.state-item-box')
        .evaluate((el) => getComputedStyle(el).fill);
      const incoming = board.locator('.state-edge-copy.motion-enter').first();
      const outgoing = board.locator('.state-edge-copy.motion-exit').first();
      const edgeIn = await opacity(incoming),
        edgeOut = await opacity(outgoing);
      assert(between(edgeIn) && between(edgeOut));
      assert(between(await opacity(board.locator('[data-item-id="previous-2"]'))));
      assert(
        between(
          await opacity(
            board.locator('[data-item-id="previous-2"] .state-item-detail.motion-enter'),
          ),
        ),
      );
      assert(between(await opacity(board.locator('.explainer-step-copy.motion-enter'))));
      assert(between(await opacity(stableItem.locator('.state-change-ring'))));
      await shot('kmeans-mid-transition');
      await finish(board);
      const finalFill = await stableItem
        .locator('.state-item-box')
        .evaluate((el) => getComputedStyle(el).fill);
      assert.notEqual(halfFill, oldFill);
      assert.notEqual(halfFill, finalFill);
      assert.equal(await stableItem.evaluate((el, old) => el === old, stableNode), true);
      assert.equal(await unchangedEdge.evaluate((el, old) => el === old, stableEdge), true);
      assert.equal(
        await board.locator('[data-item-id="previous-2"]').getAttribute('aria-hidden'),
        'false',
      );
      assert.equal(await opacity(board.locator('[data-item-id="previous-2"]')), 1);
      assert.equal(await board.evaluate((el) => el.getBoundingClientRect().height), boardHeight);
      assert(
        Math.abs((await page.locator('.chat-scroll').evaluate((el) => el.scrollTop)) - top) <= 1,
      );
      await shot('kmeans-after-transition');
      // A centroid has multiple incoming/outgoing relationships.
      const inspected = board.locator('[data-item-id="previous-1"]');
      await inspected.hover();
      await frame(page);
      assert((await board.locator('.state-edge.is-connected').count()) >= 3);
      assert((await board.locator('.state-item.is-connected').count()) >= 4);
      assert((await board.locator('.state-item.is-muted').count()) > 0);
      await page.mouse.move(0, 0);
      await inspected.focus();
      assert((await board.locator('.state-edge.is-connected').count()) >= 3);
      assert(
        (await board.locator('.state-board-inspection .inspection-copy').textContent()).includes(
          'Cluster 2 · before update',
        ),
      );
      await shot('state-board-hover-focus');
      await page.keyboard.press('Escape');
      assert.equal(await board.locator('.state-edge.is-connected').count(), 0);
      await button(board, 'Next').focus();
      assert.equal(await board.locator('.state-item.is-muted').count(), 0);

      await align(ownership);
      const original = ownership.locator('[data-item-id="main-s"]');
      const originalNode = await original.elementHandle();
      await shot('ownership-before');
      await button(ownership, 'Next').click();
      await phase(ownership, 0.5);
      assert(between(await opacity(ownership.locator('.state-edge-copy.motion-exit'))));
      assert(between(await opacity(ownership.locator('.state-edge-copy.motion-enter'))));
      assert(between(await opacity(ownership.locator('[data-item-id="consume-value"]'))));
      assert.equal(await original.getAttribute('data-role'), 'muted');
      await shot('ownership-mid');
      await finish(ownership);
      assert.equal(await original.evaluate((el, old) => el === old, originalNode), true);
      assert.equal(
        await ownership.locator('.state-connection').getAttribute('data-from'),
        'consume-value',
      );
      await shot('ownership-after');
      // Reverse direction tests fading to hidden, rather than just appearing.
      await button(ownership, 'Previous').click();
      await phase(ownership, 0.5);
      assert(between(await opacity(ownership.locator('[data-item-id="consume-value"]'))));
      assert.equal(
        await ownership.locator('[data-item-id="consume-value"]').getAttribute('aria-hidden'),
        'true',
      );
      assert.equal(
        await ownership.locator('[data-item-id="consume-value"]').getAttribute('tabindex'),
        null,
      );
      await finish(ownership);
      assert.equal(await opacity(ownership.locator('[data-item-id="consume-value"]')), 0);

      await align(board);
      await button(board, 'Reset').click();
      await settle(board);
      await button(board, 'Play').click();
      await page.waitForFunction(() =>
        document
          .querySelector('.explainer-step-copy:not([aria-hidden]) .explainer-step-count')
          .textContent.includes('Step 2'),
      );
      await settle(board);
      assert.equal(await board.locator('.motion-exit').count(), 0);
      assert.equal(
        await board
          .locator('.explainer-step-copy:not([aria-hidden]) .explainer-step-count')
          .textContent(),
        'Step 2 of 8',
      );
      await button(board, 'Next').click();
      assert.equal(await button(board, 'Play').getAttribute('aria-pressed'), 'false');
      await settle(board);
      // Rapid input never replays intermediate snapshots or piles up ghosts.
      for (let i = 0; i < 8; i++)
        await board
          .getByRole('button', { name: new RegExp(`^Go to step ${i % 2 ? 2 : 1}:`) })
          .dispatchEvent('click');
      assert((await board.locator('.explainer-step-copy').count()) <= 2);
      await settle(board);
      assert.equal(await board.locator('.motion-exit').count(), 0);
      await button(board, 'Play').click();
      await page.getByRole('textbox', { name: 'Message', exact: true }).focus();
      await page.locator('.chat-scroll').evaluate((el) => {
        el.scrollTop = el.scrollHeight;
      });
      await page.waitForFunction(
        () => document.querySelector('.explainer').dataset.motion === 'off',
      );
      assert.equal(await button(board, 'Play').getAttribute('aria-pressed'), 'false');
      assert.equal(await board.locator('.motion-exit').count(), 0);
      assert.equal(
        await page.getByRole('textbox', { name: 'Message', exact: true }).inputValue(),
        'Motion QA draft',
      );
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      assert.deepEqual(errors, []);
      assert.deepEqual(requests, []);
      results.push({
        theme,
        width,
        rust: { start, mid, end },
        kmeans: { edgeIn, edgeOut, halfFill },
        ownership: 'passed',
        interaction: 'passed',
        scroll: 'stable',
      });
      await context.close();
    }
  }
  // Preference changes settle even an in-flight transition, without disabling Play.
  for (const reducedMotion of ['reduce', 'no-preference']) {
    const context = await browser.newContext({
      viewport: { width: 1600, height: 1500 },
      reducedMotion,
    });
    const page = await context.newPage();
    await page.goto(`${base}/tests/qa.html?batch=c1&theme=dark`);
    const sequence = page.locator('.message-surface').first();
    await align(sequence);
    await jump(sequence, 4);
    await button(sequence, 'Next').click();
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await frame(page);
    assert.equal(await sequence.locator('.motion-exit').count(), 0);
    assert.equal(await sequence.evaluate((el) => el.getAnimations({ subtree: true }).length), 0);
    const pointer = sequence.locator('.sequence-pointer');
    assert.equal(await pointer.getAttribute('data-target'), 'a1');
    const matrix = await pointer.evaluate(
      (el) => new DOMMatrix(getComputedStyle(el).transform).m41,
    );
    const cellWidth = await pointer.evaluate((el) => el.getBoundingClientRect().width);
    assert(Math.abs(matrix - cellWidth) < 0.1);
    await button(sequence, 'Reset').click();
    await button(sequence, 'Play').click();
    await page.waitForFunction(() => document.querySelector('.sequence-cell[data-role="active"]'));
    assert.equal(
      await sequence.locator('.sequence-cell[data-role="active"]').getAttribute('data-item-id'),
      'a2',
    );
    await button(sequence, 'Pause').click();
    await context.close();
  }
  // Playwright's already-installed recorder supplies one short real-time review.
  const recording = await browser.newContext({
    viewport: { width: 1600, height: 1800 },
    recordVideo: { dir: output, size: { width: 1280, height: 1440 } },
  });
  const film = await recording.newPage();
  await film.route('**/*', (route) =>
    route.request().url().startsWith(base) ? route.continue() : route.abort(),
  );
  await film.goto(`${base}/tests/qa.html?batch=layout&theme=light`);
  const filmedBoard = film.locator('.message-surface').first();
  await align(filmedBoard);
  const cameraTop = await film.locator('.chat-scroll').evaluate((el) => el.scrollTop);
  await button(filmedBoard, 'Play').dispatchEvent('click');
  await film.waitForFunction(() =>
    document
      .querySelector('.explainer-step-copy:not([aria-hidden]) .explainer-step-count')
      .textContent.includes('Step 4'),
  );
  await settle(filmedBoard);
  await button(filmedBoard, 'Pause').dispatchEvent('click');
  assert(
    Math.abs((await film.locator('.chat-scroll').evaluate((el) => el.scrollTop)) - cameraTop) <= 1,
  );
  assert((await filmedBoard.locator('.state-board').boundingBox()).y >= 88);
  await recording.close();
  await film.video().saveAs(`${output}/kmeans-playback.webm`);
  await writeFile(
    `${output}/results.json`,
    JSON.stringify({ matrix: results, reducedMotion: 'passed' }, null, 2) + '\n',
  );
  console.log(
    'Passed midpoint interpolation, identity, relationship inspection, playback, cleanup and reduced-motion acceptance.',
  );
} finally {
  await browser.close();
}
