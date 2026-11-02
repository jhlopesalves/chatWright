/** Authored Artifact fixtures for offline runtime QA only (`tests/qa.html?batch=artifact`).
 *
 * These are NOT production templates and are never sent to a model. They prove
 * that the unchanged sandbox (`allow-scripts` + restrictive CSP) supports the
 * interaction model the Visual-mode Artifact contract asks for: persistent
 * SVG objects, CSS-interpolated state changes, direct manipulation, keyboard
 * access, a single playback timer, deterministic Reset and reduced motion. */

const fence = (lang: string, text: string) => '```' + lang + '\n' + text.trim() + '\n```';

/** One HTML document plus separate CSS/JS fences: the single-Artifact contract. */
export const kmeansHtml = String.raw`
<main class="km" aria-labelledby="km-title">
  <header class="km-header">
    <h1 id="km-title">k-means with two centroids</h1>
    <p id="km-status" aria-live="polite"></p>
  </header>
  <div class="km-stage" id="km-stage">
    <svg id="km-svg" role="group" aria-label="Five points and two centroids"></svg>
  </div>
  <div class="km-controls" role="group" aria-label="Step controls">
    <button type="button" id="km-prev">Previous</button>
    <button type="button" id="km-play" class="km-primary" aria-pressed="false">Play</button>
    <button type="button" id="km-next">Next</button>
    <button type="button" id="km-reset">Reset</button>
  </div>
  <p class="km-hint">Drag a point, or focus it and use the arrow keys. Assignments and means update immediately.</p>
</main>`;

export const kmeansCss = String.raw`
:root { color-scheme: light; --ink: #1f2933; --muted: #66727f; --line: #d5dbe1;
  --c1: #2f6f9f; --c2: #b4572e; --neutral: #8a96a3; --focus: #1d4ed8;
  --t-feedback: 160ms; --t-emphasis: 280ms; --t-move: 550ms; }
:root[data-motion='reduced'] { --t-feedback: 0ms; --t-emphasis: 0ms; --t-move: 0ms; }
* { box-sizing: border-box; }
html, body { height: 100%; margin: 0; }
body { font: 14px/1.45 system-ui, sans-serif; color: var(--ink); background: #fbfcfd; overflow: hidden; }
.km { height: 100%; display: flex; flex-direction: column; gap: 10px; padding: 14px; }
.km-header h1 { margin: 0; font-size: 1.05rem; }
/* Reserve caption space so wrapping cannot resize the stage mid-transition. */
.km-header p { margin: 2px 0 0; color: var(--muted); min-height: 4.35em; }
.km-stage { flex: 1; min-height: 160px; border: 1px solid var(--line); border-radius: 10px; background: #fff; }
.km-stage svg { display: block; width: 100%; height: 100%; touch-action: none; }
.km-controls { display: flex; flex-wrap: wrap; gap: 8px; }
.km-controls button { font: inherit; min-height: 36px; padding: 6px 14px; border-radius: 8px;
  border: 1px solid var(--line); background: #fff; color: var(--ink); cursor: pointer;
  transition: background-color var(--t-feedback) ease, border-color var(--t-feedback) ease; }
.km-controls button:hover:not(:disabled) { background: #eef2f6; }
.km-controls button:disabled { opacity: .45; cursor: default; }
.km-controls .km-primary { background: var(--ink); border-color: var(--ink); color: #fff; min-width: 88px; }
.km-controls .km-primary:hover:not(:disabled) { background: #3a4754; }
.km-controls .km-primary[aria-pressed='true'] { background: #fff; color: var(--ink); border-color: var(--ink); }
button:focus-visible, .km-point:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
.km-hint { margin: 0; color: var(--muted); font-size: .9em; }
/* Persistent objects: only their transform/fill/stroke/opacity change. */
.km-point, .km-centroid { transition: transform var(--t-move) cubic-bezier(.2,.7,.2,1); }
.km-point { cursor: grab; outline: none; }
.km-point.is-dragging, .is-resizing .km-point, .is-resizing .km-centroid { transition: none; }
.km-point.is-dragging { cursor: grabbing; }
.km-dot { fill: var(--neutral); stroke: #fff; stroke-width: 2;
  transition: fill var(--t-emphasis) ease, stroke var(--t-emphasis) ease, r var(--t-feedback) ease; }
.km-point[data-cluster='1'] .km-dot { fill: var(--c1); }
.km-point[data-cluster='2'] .km-dot { fill: var(--c2); }
.km-ring { fill: none; stroke: var(--ink); stroke-width: 2; opacity: 0; transition: opacity var(--t-feedback) ease; }
.km-point:hover .km-ring, .km-point:focus-visible .km-ring, .km-point.is-dragging .km-ring { opacity: 1; }
.km-point.is-dragging .km-dot { r: 11px; }
.km-label { font-size: 12px; fill: var(--ink); paint-order: stroke; stroke: #fff; stroke-width: 3px; }
.km-centroid-mark { stroke-width: 3; fill: #fff; }
.km-centroid[data-id='1'] .km-centroid-mark { stroke: var(--c1); }
.km-centroid[data-id='2'] .km-centroid-mark { stroke: var(--c2); }
.km-centroid .km-label { font-weight: 600; }
@media (max-width: 420px) { .km { padding: 10px; } .km-controls button { flex: 1 1 40%; } }`;

export const kmeansJs = String.raw`
(() => {
  const NS = 'http://www.w3.org/2000/svg';
  const LAST = 4, MOVE_MS = 550, DWELL_MS = 900;
  const initialPoints = [
    { id: 'A', x: .15, y: .25 }, { id: 'B', x: .25, y: .35 }, { id: 'C', x: .45, y: .45 },
    { id: 'D', x: .75, y: .70 }, { id: 'E', x: .85, y: .80 },
  ];
  const initialCentroids = [{ id: '1', x: .10, y: .10 }, { id: '2', x: .40, y: .30 }];
  const captions = ['Initial centroids; no point is assigned yet',
    'Assign each point to its nearest centroid',
    'Move each centroid to the mean of its points',
    'Reassign points to the nearest updated centroid',
    'Move centroids to the new means'];
  // One explicit state model; everything visible derives from it.
  let points, step, playTimer = null, size = { w: 0, h: 0 };
  const svg = document.getElementById('km-svg');
  const stage = document.getElementById('km-stage');
  const status = document.getElementById('km-status');
  const buttons = Object.fromEntries(['prev', 'play', 'next', 'reset'].map(n => [n, document.getElementById('km-' + n)]));
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  const applyMotion = () => {
    document.documentElement.dataset.motion = reduce.matches ? 'reduced' : 'full';
    // A duration change alone does not settle transitions already in progress.
    if (reduce.matches) for (const animation of document.getAnimations()) animation.finish();
  };
  applyMotion(); reduce.addEventListener('change', applyMotion);

  const nearest = (p, cs) => cs.reduce((best, c) => Math.hypot(p.x - c.x, p.y - c.y) < Math.hypot(p.x - best.x, p.y - best.y) ? c : best).id;
  const mean = (ps, fallback) => ps.length ? { x: ps.reduce((s, p) => s + p.x, 0) / ps.length, y: ps.reduce((s, p) => s + p.y, 0) / ps.length } : fallback;
  /** Deterministic snapshots 0..LAST computed from the current point positions. */
  function snapshots() {
    const out = [{ assign: points.map(() => null), centroids: initialCentroids.map(c => ({ ...c })) }];
    let centroids = out[0].centroids, assign = out[0].assign;
    for (let s = 1; s <= LAST; s++) {
      if (s % 2) assign = points.map(p => nearest(p, centroids));
      else centroids = centroids.map(c => ({ id: c.id, ...mean(points.filter((_, i) => assign[i] === c.id), c) }));
      out.push({ assign, centroids });
    }
    return out;
  }

  // Build persistent objects once; later steps only update attributes/styles.
  const el = (tag, attrs = {}, parent = svg) => { const n = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v); parent.append(n); return n; };
  const centroidNodes = initialCentroids.map(c => {
    const g = el('g', { class: 'km-centroid', 'data-id': c.id, 'aria-hidden': 'true' });
    el('path', { class: 'km-centroid-mark', d: 'M0 -11 L11 0 L0 11 L-11 0 Z' }, g);
    el('text', { class: 'km-label', x: 14, y: -10 }, g).textContent = 'C' + c.id;
    return g;
  });
  const pointNodes = initialPoints.map((p, index) => {
    const g = el('g', { class: 'km-point', tabindex: '0', role: 'button', 'data-id': p.id });
    el('circle', { class: 'km-ring', r: 15 }, g);
    el('circle', { class: 'km-dot', r: 8 }, g);
    const label = el('text', { class: 'km-label', x: 13, y: 4 }, g);
    g.addEventListener('pointerdown', event => startDrag(event, index, g));
    g.addEventListener('keydown', event => nudge(event, index));
    return { g, label };
  });

  const toPx = p => ({ x: 28 + p.x * Math.max(size.w - 56, 1), y: 28 + p.y * Math.max(size.h - 56, 1) });
  const place = (node, p) => { const { x, y } = toPx(p); node.style.transform = 'translate(' + x.toFixed(2) + 'px, ' + y.toFixed(2) + 'px)'; };

  function render() {
    const snap = snapshots()[step];
    points.forEach((p, i) => {
      const { g, label } = pointNodes[i], cluster = snap.assign[i];
      place(g, p);
      if (cluster) g.dataset.cluster = cluster; else delete g.dataset.cluster;
      // Cluster is conveyed by label text as well as colour.
      label.textContent = cluster ? p.id + ' · C' + cluster : p.id;
      g.setAttribute('aria-label', 'Point ' + p.id + (cluster ? ', assigned to centroid ' + cluster : ', unassigned') + '. Drag or use arrow keys to move.');
    });
    snap.centroids.forEach((c, i) => {
      place(centroidNodes[i], c);
    });
    document.body.dataset.step = String(step);
    status.textContent = 'Step ' + step + ' of ' + LAST + ' · ' + captions[step];
    buttons.prev.disabled = step === 0;
    buttons.next.disabled = step === LAST;
    buttons.play.disabled = step === LAST && !playTimer;
    buttons.play.textContent = playTimer ? 'Pause' : 'Play';
    buttons.play.setAttribute('aria-pressed', String(!!playTimer));
  }
  const go = next => { step = Math.max(0, Math.min(LAST, next)); render(); };

  // Exactly one timer; Pause, Reset, the final step and hiding all stop it.
  function pause() { clearTimeout(playTimer); playTimer = null; render(); }
  function tick() {
    playTimer = null;
    go(step + 1);
    if (step < LAST) playTimer = setTimeout(tick, (reduce.matches ? 0 : MOVE_MS) + DWELL_MS);
    render();
  }
  function play() {
    if (playTimer) return;
    if (step === LAST) step = 0;
    playTimer = setTimeout(tick, reduce.matches ? 250 : 350);
    render();
  }
  buttons.play.addEventListener('click', () => (playTimer ? pause() : play()));
  buttons.prev.addEventListener('click', () => { pause(); go(step - 1); });
  buttons.next.addEventListener('click', () => { pause(); go(step + 1); });
  buttons.reset.addEventListener('click', reset);
  document.addEventListener('visibilitychange', () => { if (document.hidden) pause(); });
  function reset() {
    clearTimeout(playTimer); playTimer = null;
    points = initialPoints.map(p => ({ ...p }));
    step = 0;
    render();
  }

  // Direct manipulation: dragging updates assignments/means immediately.
  const clamp = v => Math.max(0, Math.min(1, v));
  function startDrag(event, index, g) {
    event.preventDefault();
    pause();
    g.setPointerCapture(event.pointerId);
    g.classList.add('is-dragging');
    g.focus({ preventScroll: true });
    const move = e => {
      const box = svg.getBoundingClientRect();
      points[index] = { ...points[index], x: clamp((e.clientX - box.left - 28) / Math.max(size.w - 56, 1)), y: clamp((e.clientY - box.top - 28) / Math.max(size.h - 56, 1)) };
      render();
    };
    const end = () => { g.classList.remove('is-dragging'); g.removeEventListener('pointermove', move); g.removeEventListener('pointerup', end); g.removeEventListener('pointercancel', end); };
    g.addEventListener('pointermove', move);
    g.addEventListener('pointerup', end);
    g.addEventListener('pointercancel', end);
  }
  function nudge(event, index) {
    const delta = { ArrowLeft: [-.04, 0], ArrowRight: [.04, 0], ArrowUp: [0, -.04], ArrowDown: [0, .04] }[event.key];
    if (!delta) return;
    event.preventDefault();
    pause();
    points[index] = { ...points[index], x: clamp(points[index].x + delta[0]), y: clamp(points[index].y + delta[1]) };
    render();
  }

  // Responsive: the SVG coordinate system follows the iframe stage size. Layout
  // changes caused by resizing are applied without animating the objects.
  new ResizeObserver(([entry]) => {
    size = { w: entry.contentRect.width, h: entry.contentRect.height };
    svg.setAttribute('viewBox', '0 0 ' + size.w + ' ' + size.h);
    svg.classList.add('is-resizing');
    render();
    requestAnimationFrame(() => requestAnimationFrame(() => svg.classList.remove('is-resizing')));
  }).observe(stage);
  reset();
  console.info('k-means fixture ready');
})();`;

/** A second response with two independent HTML documents, each self-contained
 * with inline CSS/JS (the multi-Artifact contract). The first also probes the
 * offline boundary: inline animation must work, network resources must not. */
export const offlineProbeHtml = String.raw`
<!doctype html>
<html lang="en">
<head>
<link rel="stylesheet" href="https://artifact-probe.invalid/style.css">
<style>
  @font-face { font-family: Remote; src: url(https://artifact-probe.invalid/font.woff2); }
  body { font: 14px system-ui, sans-serif; margin: 16px; color: #1f2933; }
  #bar { width: 40px; height: 16px; background: #2f6f9f; border-radius: 4px;
    transition: transform 600ms linear; }
  #bar.moved { transform: translateX(200px); }
  @keyframes fade { from { opacity: 0 } to { opacity: 1 } }
  #keyframed { animation: fade 800ms linear both; }
  .remote-font { font-family: Remote, system-ui, sans-serif; }
</style>
</head>
<body>
<h1>Offline probe</h1>
<div id="bar" aria-hidden="true"></div>
<p id="keyframed">Inline keyframes</p>
<p class="remote-font">Remote font must fail; local fallback remains readable.</p>
<button type="button" id="move">Move</button>
<output id="inline-js">pending</output>
<img alt="" src="https://artifact-probe.invalid/image.png">
<script src="https://artifact-probe.invalid/library.js"></script>
<script>
  document.getElementById('inline-js').textContent = 'inline script ran';
  document.getElementById('move').addEventListener('click', () => document.getElementById('bar').classList.toggle('moved'));
  let frames = 0; const count = () => { if (++frames < 5) requestAnimationFrame(count); else console.log('rAF frames', frames); };
  requestAnimationFrame(count);
  fetch('https://artifact-probe.invalid/data.json').then(() => console.error('UNSAFE fetch')).catch(() => console.log('blocked fetch'));
  try { new WebSocket('wss://artifact-probe.invalid/socket'); console.log('socket constructed'); } catch { console.log('blocked socket'); }
  console.log('library loaded', typeof window.RemoteLibrary);
</script>
</body>
</html>`;

export const inlineToggleHtml = String.raw`
<style>button { font: inherit; } #state[data-on='true'] { font-weight: 700; }</style>
<h1>Inline toggle</h1>
<button type="button" id="toggle" aria-pressed="false">Toggle</button>
<span id="state" data-on="false">off</span>
<script>
  const toggle = document.getElementById('toggle'), state = document.getElementById('state');
  toggle.addEventListener('click', () => { const on = state.dataset.on !== 'true';
    state.dataset.on = String(on); state.textContent = on ? 'on' : 'off'; toggle.setAttribute('aria-pressed', String(on)); });
</script>`;

export const artifactQaMessages = {
  kmeans: [
    'A draggable k-means explainer. Step through assignment and centroid updates.',
    fence('html', kmeansHtml),
    fence('css', kmeansCss),
    fence('js', kmeansJs),
  ].join('\n\n'),
  inline: [
    'Two independent documents; each carries its own CSS and JavaScript inline.',
    fence('html', offlineProbeHtml),
    fence('html', inlineToggleHtml),
  ].join('\n\n'),
};
