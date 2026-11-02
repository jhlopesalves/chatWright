# Batch C.1: interactive visual explanations

Visual requests now expose `render_explainer` alongside the existing chart and diagram tools. Study + Visual adds the same tools to Study's learning activity. Ordinary and Study-only requests do not advertise the explainer. The instructions distinguish quantitative charts, genuine graph relationships, spatial explanations and bespoke sandboxed Artifacts. A learning activity after a visual remains optional.

For “Teach me indexing, slicing and iteration over `[10,20,30,40,50]` visually and interactively”, the intended tool is one sequence explainer. The canonical example is `tests/fixtures/rust-array-explainer.json`, shared by Rust, component tests and the offline browser fixture. It shows the whole array, `arr[2]`, the inclusive visual span for `&arr[1..4]`, then five iteration positions. The original indices remain visible. Inspection explains the slice's local indices without inventing another collection.

## Contract and boundaries

Exactly three explainer types are supported:

| Type          | Structure                                                                | Limits                                                             |
| ------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| `sequence`    | Ordered indexed cells, pointers, inclusive ranges and snapshot overrides | 1–60 items; 1–40 steps; 0–6 pointers and ranges per step           |
| `comparison`  | Named panels containing semantic items                                   | 2–4 panels; 1–20 items per panel                                   |
| `state_board` | Named lanes, item snapshots and connections                              | 1–6 lanes; 1–50 items total; 1–30 steps; 0–50 connections per step |

Titles are at most 160 characters; descriptions and step explanations 1,000; labels 200; item detail 500; index labels and identifiers 80. Identifiers use ASCII letters, numbers, underscores and hyphens. Panel, lane and item identifiers are unique across an explainer. References must identify items, rather than regions. A step can override an item only once. Both validators reject reversed ranges; range endpoints are inclusive and follow the original item order.

Steps are independent snapshots over the base spec. Missing/null override roles and detail preserve the base values. `hidden: true` hides a board item and its drawn connections while reserving its spatial slot. Null/false displays it. Base and step data are bounded and validated in Rust and again before frontend rendering. The provider schema requires all fields, with nullable values for optional data; old persisted diagrams may omit roles.

The closed role vocabulary is `neutral`, `active`, `selected`, `range`, `source`, `target`, `success`, `warning`, `muted`. Light and dark semantic tokens control colour. Active and selected states also use weight, border or markers; muted state uses a dashed border; comparisons and board items label non-neutral roles. No model-supplied coordinates, attributes, styles, HTML, SVG, JavaScript, handlers or URL fields are accepted. Text is escaped by Svelte. Native SVG elements and paths are authored entirely by the renderer. The existing Artifact implementation, CSP and `sandbox="allow-scripts"` remain unchanged.

The regular local registry executes the new tool with the existing request selection, cancellation and loop bounds. The result is only `{surfaceId, kind, status}`. Charts, diagrams and explainers share a three-visual budget; learning activities retain the overall eight-surface/tool-call bound. The existing 64 KiB tool-argument and 256 KiB persisted-surface limits still apply, even when the individual collection limits would allow a larger document.

## Persistence and interaction

Migration 012 rebuilds only the leaf `message_surfaces` table under a Rust-owned transaction, copying the original JSON text and all seven columns verbatim. Migration 011 is unchanged. The CHECK allows exactly chart, diagram, explainer and learning activity. Foreign-key enforcement stays enabled; integrity is checked before commit. Errors roll back the replacement and schema version together. This follows SQLite's [documented table-rebuild approach](https://www.sqlite.org/lang_altertable.html#otheralter), with enforcement retained because this relation has no inbound foreign keys.

Explainers use the same hydration relation and branch-copy path as the older surface kinds. Hydration still uses nine SELECTs per non-empty selection, including histories containing explainers. Branches allocate new surface/run identities, preserve payloads and sequence, and deletion cascades. Malformed payloads show the unavailable-surface message; tool provenance remains in the message's existing request details.

Previous, Play/Pause, Next and Reset use local component state. Playback advances every 1,200 ms, stops at the last step, and stops on manual navigation, Reset, document hiding, leaving the viewport or component destruction. There is no interaction persistence or provider request during stepping or inspection. Cleanup uses Svelte's [component lifecycle](https://svelte.dev/docs/svelte/lifecycle-hooks). Reduced-motion settings remove CSS transitions but retain explicitly requested discrete stepping.

The sequence uses aligned native grid tracks for cells, pointers and bracket spans. Overflow stays within its own viewport, and stepping reveals the active cell by moving only that viewport. State boards use a deterministic fixed lane/item layout, including hidden item slots. Comparisons are side by side when there is room and stack below 700 px. All three have an expandable text representation generated from the same resolved spec. The controls use the shared icon family, a compact transport group and a separate Reset action; mobile targets remain at least 44 px.

## Verification

The focused tests are `src-tauri/src/batch_c1_tests.rs`, `tests/batch-c1.test.ts` and `tests/feature-batch-c1-qa.py`. The existing SSE-loop test now includes a sequence explainer among charts and learning activities through both provider adapters, proving shared visual-limit enforcement and concise tool results without paid calls.

The frozen `tests/fixtures/schema-v11.sql` snapshot comes from baseline `625085a`, independently of the current migration chain. Regression tests insert all three older kinds, compare every stored column and payload byte, exercise foreign keys and constraints, reopen twice, branch and delete. A failed migration leaves schema 11 and its original relation intact. Existing schema-10 and earlier historical drift fixtures also migrate through 012.

The Chromium acceptance matrix covers light/dark at 1600, 1366×768, 900, 700, 390 and 320 px. It checks five aligned indices, active-state changes, the three-cell bracket, pointer movement, step counts, Reset, Play/Pause, keyboard controls, text alternatives, 44 px mobile controls, colour contrast and non-colour cues, large 60-cell sequences, reduced motion, preserved composer drafts, no extra messages and no external requests. The ownership/move and `&str`/`String` comparison examples are real fixtures.

Run the full suite with `pnpm verify`, then run the five existing Chromium scripts and the focused `uv run --with playwright python tests/feature-batch-c1-qa.py` against `pnpm dev`. Run CPU-heavy matrices separately from the full frontend suite to avoid contention with the existing five-second large-history test. Results and screenshots are under `test-results/feature-batch-c1/`; those generated files are ignored by Git. No live user database is used.

Android verification requires a JDK, adb, SDK and NDK; these are absent in this environment. Browser/device-width coverage is not a native Android build. No live-model evaluation was performed: tool choice is tested through policy/schema contracts and the reference scenario, rather than claimed from a model response.
