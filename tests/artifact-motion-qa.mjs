/** Offline Artifact motion/interactivity acceptance. Run against `pnpm dev`:
 * PLAYWRIGHT_MODULE=/path/to/playwright/index.mjs node tests/artifact-motion-qa.mjs
 *
 * Uses only the authored fixtures in tests/artifact-fixtures.ts (no model, no
 * Tauri, no provider calls). The app document is served under the production
 * CSP shape, including Tauri's per-response script nonce, so the sandboxed
 * Blob iframe inherits the same policy it would in a release build. */
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || 'playwright');
const output = resolve(process.env.QA_OUTPUT || '.internal/test-results/artifact-motion');
const base = process.env.QA_BASE_URL || 'http://127.0.0.1:1420';
const NONCE = 'offline-artifact-script-nonce';
const CSP =
  "default-src 'self'; frame-src blob:; object-src 'none'; " +
  "img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; " +
  `script-src 'self' 'nonce-${NONCE}'`;
await mkdir(output, { recursive: true });
const browser = await chromium.launch({
  executablePath: process.env.QA_CHROMIUM || '/usr/bin/google-chrome',
  headless: true,
  args: ['--no-sandbox'],
});
const results = {};
const forbidden = [];

async function open(context, query = 'batch=artifact') {
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.route('**/*', async (route) => {
    const url = route.request().url();
    if (url.startsWith(`${base}/tests/qa.html?`)) {
      const response = await route.fetch();
      const body = (await response.text()).replace(
        '<meta charset="UTF-8" />',
        `<meta charset="UTF-8" /><meta name="artifact-script-nonce" content="${NONCE}">`,
      );
      return route.fulfill({
        response,
        body,
        headers: { ...response.headers(), 'content-security-policy': CSP },
      });
    }
    if (url.startsWith(base) || url.startsWith('blob:') || url.startsWith('data:'))
      return route.continue();
    // Reached only if the browser actually attempts network I/O.
    forbidden.push(url);
    return route.abort();
  });
  // Observe actual handshakes: routeWebSocket intercepts construction before
  // CSP checks, so using it here would mask the boundary we intend to test.
  const network = await context.newCDPSession(page);
  await network.send('Network.enable');
  const sockets = new Map();
  network.on('Network.webSocketCreated', ({ requestId, url }) => sockets.set(requestId, url));
  network.on('Network.webSocketWillSendHandshakeRequest', ({ requestId }) => {
    const url = sockets.get(requestId);
    if (url && !['localhost', '127.0.0.1'].includes(new URL(url).hostname)) forbidden.push(url);
  });
  await page.goto(`${base}/tests/qa.html?${query}`);
  await page.getByRole('textbox', { name: 'Message', exact: true }).waitFor();
  return { page, errors };
}
async function openArtifact(page, messageIndex, name = 'Open Artifact') {
  const message = page.locator('.message.assistant').nth(messageIndex);
  await message.hover();
  await message.getByRole('button', { name, exact: true }).click();
  assert.equal(
    await page.locator('iframe[title="Artifact preview"]').count(),
    0,
    'opening must be inert',
  );
  await page.getByRole('button', { name: 'Run', exact: true }).click();
  const iframe = page.locator('iframe[title="Artifact preview"]');
  assert.equal(await iframe.getAttribute('sandbox'), 'allow-scripts');
  const handle = await iframe.elementHandle();
  let frame = await handle.contentFrame();
  for (let i = 0; !frame?.url().startsWith('blob:') && i < 50; i++) {
    await page.waitForTimeout(20);
    frame = await (await iframe.elementHandle()).contentFrame();
  }
  return { frame, locator: page.frameLocator('iframe[title="Artifact preview"]') };
}
const nextFrame = (frame) =>
  frame.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
/** Freeze real browser transitions inside the sandbox at a reproducible point. */
async function phase(frame, fraction) {
  await nextFrame(frame);
  return frame.evaluate((fraction) => {
    const animations = document.getAnimations();
    for (const animation of animations) {
      animation.pause();
      animation.currentTime = Number(animation.effect.getTiming().duration) * fraction;
    }
    return animations.length;
  }, fraction);
}
async function finish(frame) {
  await frame.evaluate(() => {
    for (const a of document.getAnimations()) a.finish();
  });
  await nextFrame(frame);
}
const translate = (frame, selector) =>
  frame.evaluate((selector) => {
    const m = new DOMMatrix(getComputedStyle(document.querySelector(selector)).transform);
    return { x: m.m41, y: m.m42 };
  }, selector);
const fill = (frame, selector) =>
  frame.evaluate((s) => getComputedStyle(document.querySelector(s)).fill, selector);
const step = (frame) => frame.evaluate(() => Number(document.body.dataset.step));
const strictlyBetween = (a, m, b) => Math.min(a, b) + 0.5 < m && m < Math.max(a, b) - 0.5;
/** Every visible object state, used to prove Reset is deterministic. */
const snapshot = (frame) =>
  frame.evaluate(() =>
    Array.from(document.querySelectorAll('.km-point, .km-centroid'), (el) => [
      el.dataset.id,
      el.style.transform,
      el.dataset.cluster ?? '',
      el.textContent,
      getComputedStyle(el).transform,
      getComputedStyle(el.querySelector('circle.km-dot, path.km-centroid-mark')).fill,
    ]),
  );
async function layoutChecks(frame, label) {
  const box = await frame.evaluate(() => {
    const doc = document.documentElement;
    const svg = document.querySelector('svg').getBoundingClientRect();
    const stage = document.querySelector('.km-stage').getBoundingClientRect();
    const buttons = Array.from(document.querySelectorAll('button'), (b) =>
      b.getBoundingClientRect(),
    );
    const objects = Array.from(document.querySelectorAll('.km-point, .km-centroid'), (el) =>
      el.getBoundingClientRect(),
    );
    return {
      overflowX: doc.scrollWidth - doc.clientWidth,
      overflowY: doc.scrollHeight - doc.clientHeight,
      viewport: { w: innerWidth, h: innerHeight },
      svg: { w: svg.width, h: svg.height, left: svg.left, top: svg.top },
      stage: { w: stage.width, h: stage.height },
      buttonsInside: buttons.every(
        (b) => b.left >= 0 && b.right <= innerWidth + 0.5 && b.bottom <= innerHeight + 0.5,
      ),
      objectsInside: objects.every(
        (o) =>
          o.left >= svg.left - 1 &&
          o.right <= svg.right + 1 &&
          o.top >= svg.top - 1 &&
          o.bottom <= svg.bottom + 1,
      ),
    };
  });
  assert(
    box.overflowX <= 0 && box.overflowY <= 0,
    `${label}: page overflow ${JSON.stringify(box)}`,
  );
  assert(box.buttonsInside, `${label}: controls unreachable ${JSON.stringify(box)}`);
  assert(box.objectsInside, `${label}: objects outside stage ${JSON.stringify(box)}`);
  // Uses the available preview area rather than a small fixed diagram.
  assert(box.svg.w >= box.viewport.w * 0.85, `${label}: narrow stage ${JSON.stringify(box)}`);
  assert(box.svg.h >= box.viewport.h * 0.4, `${label}: short stage ${JSON.stringify(box)}`);
  return box;
}

try {
  // 1. Midpoint interpolation, identity, playback, reset, interaction, resize.
  for (const width of [1600, 390]) {
    const context = await browser.newContext({
      viewport: { width, height: width === 1600 ? 1000 : 844 },
      hasTouch: width === 390,
    });
    const { page, errors } = await open(context);
    const { frame, locator } = await openArtifact(page, 0);
    await locator.getByText('Step 0 of 4', { exact: false }).waitFor();
    await nextFrame(frame);
    await page.waitForTimeout(100);
    const shot = (name) => page.screenshot({ path: `${output}/${width}-${name}.png` });
    const initial = await snapshot(frame);
    const layout = await layoutChecks(frame, `${width} initial`);
    // Native buttons, with accessible labels on custom objects.
    assert.equal(await locator.getByRole('button', { name: /^Point A/ }).count(), 1);
    for (const name of ['Previous', 'Play', 'Next', 'Reset'])
      assert.equal(await locator.getByRole('button', { name, exact: true }).count(), 1);

    // Step 0 -> 1: assignment changes emphasis (fill interpolates).
    const neutral = await fill(frame, '.km-point[data-id="A"] .km-dot');
    await locator.getByRole('button', { name: 'Next', exact: true }).click();
    assert((await phase(frame, 0.5)) > 0, 'assignment produced no transition');
    const midFill = await fill(frame, '.km-point[data-id="A"] .km-dot');
    await shot('assign-mid');
    await finish(frame);
    const endFill = await fill(frame, '.km-point[data-id="A"] .km-dot');
    assert(
      midFill !== neutral && midFill !== endFill,
      JSON.stringify({ neutral, midFill, endFill }),
    );
    assert.match(await frame.textContent('.km-point[data-id="A"] .km-label'), /A · C1/);

    // Step 1 -> 2: centroid glides; the same node moves (no rebuild).
    const centroid = '.km-centroid[data-id="2"]';
    const node = await frame.$(centroid);
    const start = await translate(frame, centroid);
    await shot('move-start');
    await locator.getByRole('button', { name: 'Next', exact: true }).click();
    await phase(frame, 0.5);
    const mid = await translate(frame, centroid);
    await shot('move-mid');
    await finish(frame);
    const end = await translate(frame, centroid);
    await shot('move-end');
    assert(strictlyBetween(start.x, mid.x, end.x), JSON.stringify({ start, mid, end }));
    assert(strictlyBetween(start.y, mid.y, end.y), JSON.stringify({ start, mid, end }));
    assert.equal(
      await frame.evaluate((n) => n === document.querySelector('.km-centroid[data-id="2"]'), node),
      true,
    );

    // Play/Pause: one timer, Pause stops, final step stops, Reset is exact.
    const play = locator.locator('#km-play');
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await finish(frame);
    assert.deepEqual(await snapshot(frame), initial);
    await play.click();
    assert.equal(await play.getAttribute('aria-pressed'), 'true');
    assert.equal(await play.textContent(), 'Pause');
    await frame.waitForFunction(() => Number(document.body.dataset.step) >= 2);
    await play.click();
    const paused = await step(frame);
    assert.equal(await play.textContent(), 'Play');
    await page.waitForTimeout(1800);
    assert.equal(await step(frame), paused, 'Pause did not stop playback');
    await play.click();
    await frame.waitForFunction(() => document.body.dataset.step === '4', null, { timeout: 8000 });
    await frame.waitForFunction(() => document.querySelector('#km-play').textContent === 'Play');
    await page.waitForTimeout(1600);
    assert.equal(await step(frame), 4);
    // Next during playback stops it rather than stacking timers.
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await play.click();
    await locator.getByRole('button', { name: 'Next', exact: true }).click();
    const afterNext = await step(frame);
    await page.waitForTimeout(1800);
    assert.equal(await step(frame), afterNext);

    // Direct manipulation with immediate feedback (pointer), then keyboard.
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await locator.getByRole('button', { name: 'Next', exact: true }).click();
    await finish(frame);
    const point = locator.locator('.km-point[data-id="E"]');
    const pbox = await point.boundingBox();
    const stage = await locator.locator('#km-stage').boundingBox();
    await page.mouse.move(pbox.x + pbox.width / 2, pbox.y + pbox.height / 2);
    await page.mouse.down();
    await page.mouse.move(stage.x + stage.width * 0.12, stage.y + stage.height * 0.12, {
      steps: 8,
    });
    assert.equal(
      await frame.evaluate(() => !!document.querySelector('.km-point.is-dragging')),
      true,
    );
    await page.waitForTimeout(250);
    assert.equal(
      await frame.evaluate(
        () => getComputedStyle(document.querySelector('.km-point[data-id="E"] .km-ring')).opacity,
      ),
      '1',
    );
    assert.equal(await point.getAttribute('data-cluster'), '1', 'drag did not update assignment');
    await shot('drag-feedback');
    await page.mouse.up();
    assert.equal(await frame.evaluate(() => !!document.querySelector('.is-dragging')), false);
    const keyed = locator.locator('.km-point[data-id="A"]');
    await keyed.focus();
    const before = await translate(frame, '.km-point[data-id="A"]');
    await page.keyboard.press('ArrowRight');
    await finish(frame);
    const after = await translate(frame, '.km-point[data-id="A"]');
    assert(after.x > before.x + 1, 'keyboard did not move the point');
    assert.equal(await keyed.evaluate((el) => el.matches(':focus-visible')), true);
    assert(await keyed.evaluate((el) => parseFloat(getComputedStyle(el).outlineWidth) > 0));
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await finish(frame);
    assert.deepEqual(await snapshot(frame), initial, 'Reset was not deterministic');
    // Reset while playing stops progression too, rather than only changing step.
    await play.click();
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await page.waitForTimeout(1800);
    assert.equal(await step(frame), 0);
    assert.equal(await play.getAttribute('aria-pressed'), 'false');
    // Exercise the document-hiding handler without requiring a headed browser.
    await play.click();
    await frame.evaluate(() => {
      Object.defineProperty(document, 'hidden', { configurable: true, value: true });
      document.dispatchEvent(new Event('visibilitychange'));
      delete document.hidden;
    });
    assert.equal(await play.getAttribute('aria-pressed'), 'false');
    await page.waitForTimeout(1800);
    assert.equal(await step(frame), 0);

    // Resize: relayout without overflow or lost controls.
    await page.setViewportSize({ width: width === 1600 ? 1300 : 320, height: 700 });
    await page.waitForTimeout(250);
    const resized = await layoutChecks(frame, `${width} resized`);
    await shot('resized');
    assert.deepEqual(errors, []);
    results[width] = {
      layout,
      resized,
      assign: { neutral, midFill, endFill },
      centroid: { start, mid, end },
    };
    await context.close();
  }

  // 2. Reduced motion keeps every state, control and meaning, without motion.
  {
    const context = await browser.newContext({
      viewport: { width: 1600, height: 1000 },
      reducedMotion: 'reduce',
    });
    const { page, errors } = await open(context);
    const { frame, locator } = await openArtifact(page, 0);
    await locator.getByText('Step 0 of 4', { exact: false }).waitFor();
    assert.equal(await frame.evaluate(() => document.documentElement.dataset.motion), 'reduced');
    const next = locator.getByRole('button', { name: 'Next', exact: true });
    await next.click();
    await next.click();
    await nextFrame(frame);
    assert.equal(await frame.evaluate(() => document.getAnimations().length), 0);
    assert.equal(await step(frame), 2);
    assert.match(await frame.textContent('#km-status'), /mean of its points/);
    assert.match(await frame.textContent('.km-point[data-id="B"] .km-label'), /B · C2/);
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await locator.locator('#km-play').click();
    await frame.waitForFunction(() => document.body.dataset.step === '4', null, { timeout: 8000 });
    assert.match(await frame.textContent('.km-point[data-id="B"] .km-label'), /B · C1/);
    const point = locator.locator('.km-point[data-id="A"]');
    await point.focus();
    const before = await translate(frame, '.km-point[data-id="A"]');
    await page.keyboard.press('ArrowRight');
    const after = await translate(frame, '.km-point[data-id="A"]');
    assert(after.x > before.x + 1, 'reduced motion disabled direct interaction');
    await page.screenshot({ path: `${output}/reduced-motion-final.png` });
    // A preference change also settles an animation already in flight.
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await frame.waitForFunction(() => document.documentElement.dataset.motion === 'full');
    await locator.getByRole('button', { name: 'Reset', exact: true }).click();
    await finish(frame);
    await next.click();
    await finish(frame);
    await next.click();
    assert((await phase(frame, 0.5)) > 0);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await frame.waitForFunction(() => document.documentElement.dataset.motion === 'reduced');
    await nextFrame(frame);
    assert.equal(await frame.evaluate(() => document.getAnimations().length), 0);
    assert.equal(await step(frame), 2);
    assert.deepEqual(errors, []);
    results.reducedMotion = 'passed';
    await context.close();
  }

  // 3. Offline contract: inline CSS/JS/animation run; network stays blocked.
  {
    const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
    const { page, errors } = await open(context);
    const { frame, locator } = await openArtifact(page, 1, 'Open Artifact 1');
    await locator.getByText('inline script ran').waitFor();
    await frame.evaluate(() => document.fonts.ready);
    assert.deepEqual(
      await frame.evaluate(() => Array.from(document.fonts, (font) => font.status)),
      ['error'],
    );
    const keyframeMid = await frame.evaluate(() => {
      const animation = document.getAnimations().find((a) => a.effect.target.id === 'keyframed');
      animation.pause();
      animation.currentTime = 400;
      return Number(getComputedStyle(document.querySelector('#keyframed')).opacity);
    });
    assert(keyframeMid > 0 && keyframeMid < 1, 'inline keyframes did not interpolate');
    const bar = '#bar';
    await locator.getByRole('button', { name: 'Move', exact: true }).click();
    await phase(frame, 0.5);
    const barMid = await translate(frame, bar);
    await finish(frame);
    const barEnd = await translate(frame, bar);
    assert(strictlyBetween(0, barMid.x, barEnd.x), JSON.stringify({ barMid, barEnd }));
    await page.getByRole('tab', { name: 'Console', exact: true }).click();
    const consoleEntries = page.getByLabel('Artifact console entries');
    for (const text of [
      'rAF frames 5',
      'blocked fetch',
      'library loaded undefined',
      'Sandbox blocked',
    ])
      await consoleEntries.getByText(text, { exact: false }).first().waitFor();
    assert(!(await consoleEntries.innerText()).includes('UNSAFE'));
    await page.waitForTimeout(300);
    await page.screenshot({ path: `${output}/offline-probe-console.png` });
    const toggle = await openArtifact(page, 1, 'Open Artifact 2');
    await toggle.locator.getByRole('button', { name: 'Toggle', exact: true }).click();
    assert.equal(await toggle.frame.textContent('#state'), 'on');
    assert.deepEqual(errors, []);
    results.offline = { barMid, barEnd, keyframeMid, inlineDocuments: 2 };
    await context.close();
  }
  // 4. A short real-time recording for human review of the playback.
  const recording = await browser.newContext({
    viewport: { width: 1600, height: 1000 },
    recordVideo: { dir: output, size: { width: 1600, height: 1000 } },
  });
  const film = await open(recording);
  const filmed = await openArtifact(film.page, 0);
  await filmed.locator.getByText('Step 0 of 4', { exact: false }).waitFor();
  await film.page.waitForTimeout(600);
  await filmed.locator.locator('#km-play').click();
  await filmed.frame.waitForFunction(() => document.body.dataset.step === '4', null, {
    timeout: 8000,
  });
  await film.page.waitForTimeout(900);
  await filmed.locator.getByRole('button', { name: 'Reset', exact: true }).click();
  await film.page.waitForTimeout(500);
  await recording.close();
  await film.page.video().saveAs(`${output}/kmeans-artifact-playback.webm`);

  assert.deepEqual(forbidden, [], `network attempted: ${forbidden.join(', ')}`);
  await writeFile(
    `${output}/results.json`,
    JSON.stringify({ ...results, forbidden }, null, 2) + '\n',
  );
  console.log(
    'Passed Artifact midpoint interpolation, identity, playback, reset, direct manipulation, resize, reduced-motion and offline isolation.',
  );
} finally {
  await browser.close();
}
