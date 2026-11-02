# Composer modes and native response surfaces

Batch C adds one composer launcher, explicit turn-scoped Study/Visual modes and
four production local rendering functions (including Batch C.1 explainers). Actions, modes, hosted capabilities,
execution provenance and rendered surfaces remain separate domain concepts.

## Composer and turn acceptance

`CapabilityLauncher.svelte` provides exactly Add files, Study, Visual and Web,
under Add, Modes and Tools. It uses the existing menu conventions, arrow keys,
Home/End, Escape, outside dismissal and focus restoration. Disabled mode items
remain focusable so their explanation is available. Attachment selection calls
the existing `AttachmentPicker.chooseFiles()`; previews, paste, drop, ingestion
and compatibility retain their existing owners. The input and toolbar occupy
separate compact rows; selected modes and Web use removable neutral chips.

Selections live only in an in-memory map of pending composer turns. They survive
editing, attachment selection, ingestion failure and failed preflight. The
existing generation controller calls `onAccepted` only after native persistence
acknowledges the turn. A later provider failure therefore does not restore modes.
Pending chats consume modes when `start_chat` accepts the first user message;
subsequent generation uses its persisted provenance. Consumption captures the
sending conversation identity rather than whichever conversation is now selected.
Web still uses the existing conversation/pending-chat Off/Auto state contract.

The subsequent visual polish uses compact neutral capsules with semantic icons,
quiet removal marks, a matching launcher and circular Send action. Shared button,
field, row and popover geometry is consistent across the application, with subtle
theme-aware shadows and restrained hover/focus transitions. Mobile targets remain
at least 44 pixels, and the narrowest layouts omit redundant chip icons to leave
room for labels and removal. Study choices expose a full-row selected/focus state;
visual tables align numeric columns for comparison. Reduced-motion preferences
continue to suppress transitions. Native file selection remains available while
generation runs; request-mode/Web changes remain guarded until it finishes.

Rust's `RequestMode` accepts only `study` and `visual`. `RequestPolicy` derives
instructions and the exact local registry subset from the newest logical user
turn. Unknown or unsupported function capability blocks modes before persistence
or a provider request. Ordinary later turns have empty local tool sets; retries
reuse the saved turn's modes. Personal and assistant instructions still apply.

## Persistence and historical compatibility

Migration 011 adds two tables without rebuilding existing tables:

- `message_request_modes`: constrained mode values, cascading message ownership
  and an `activity_response` flag permitted only on Study provenance. This flag
  records the implicit activity continuation and keeps hosted Web off on retries.
- `message_surfaces`: constrained kind, bounded JSON, per-message sequence,
  cascading message ownership and a unique optional reference to a tool run.

Migration 012 rebuilds only `message_surfaces` to admit `explainer`, copying every
stored column and JSON byte unchanged under one integrity-checked transaction.
The existing ownership, uniqueness, byte and sequence constraints remain. See
[interactive visual explainers](VISUAL_EXPLAINERS.md) for the schema-11 snapshot,
rollback coverage, native grammar and reference teaching scenarios.

A surface is validated before insertion and again during hydration. Malformed
stored payloads become a controlled unavailable-surface record, leaving message
text and Request details accessible. Each successful run identity creates at most
one surface, including executor retries. The transaction enforces three combined
charts/diagrams/explainers and eight total surfaces, matching the existing eight-call bound.
Successful surfaces remain present if generation subsequently fails or stops.

Page/selection hydration now uses exactly **nine top-level SELECTs** for a
non-empty selection: messages, attachments, Web summary, sources, citations, Web
activity, tool runs, request modes and surfaces. Each relation uses the same
selection subquery. `generation_result` adds its existing conversation SELECT,
for ten total. Empty selections still return after the first SELECT. There are
no per-message surface/mode queries.

Branching allocates new surface and tool-run identities, preserves payload,
sequence and mode/activity provenance, and performs no tool execution. Edited
user branches also retain their request provenance. Cascades and foreign keys
are tested with source-first and branch-first deletion paths.

The separate migration repair already present at task start is preserved in the
working tree. Before Batch C changes, its ten regression tests passed and
`pnpm tauri dev` opened an isolated SQLite backup of the existing application
(schema 10; three conversations, 37 messages). A clean system GTK environment
was required because inherited VS Code Snap schema paths caused a GTK error.
Automated regression tests do not open the live database. A schema-only version-10
snapshot, with no user rows or credentials, is checked into
`tests/fixtures/schema-v10.sql`; a missing-trigger drift case verifies that 011
does not assume historical trigger presence. Existing historical SQL migrations
were not additionally edited for Batch C.

## Production tool schemas

Every renderer accepts `{ "spec": ... }` through the existing provider-neutral
function pipeline. Root schemas stay strict objects; nested alternatives express
diagram/explainer/activity unions. All object properties are required in the provider
schema, with nullable descriptions. Unknown fields, references and unsupported
schema vocabulary are rejected locally. The small schema validator gained bounded
nested `anyOf`, consistent with the documented
[OpenAI strict-schema subset](https://developers.openai.com/api/docs/guides/structured-outputs).
OpenRouter retains its existing
[client tool calling](https://openrouter.ai/docs/guides/features/tool-calling)
request and continuation path. No live paid interoperability test is implied.

`render_chart` supports only bar, line, scatter and pie. Its semantic shape is:

```json
{
  "spec": {
    "type": "bar",
    "title": "Observed counts",
    "description": null,
    "xLabel": "Condition",
    "series": [{ "label": "Count", "valueFormat": "integer" }],
    "data": [
      { "x": "A", "values": [18] },
      { "x": "B", "values": [27] }
    ]
  }
}
```

Rows map values positionally to distinct named series. This deliberately smaller
schema avoids arbitrary record keys while keeping multiple series and missing
values explicit. Bounds are 250 rows, six series and **250 non-null plotted values
in total**, as required by the rendering bound. Scatter requires finite numeric
x values. Pie requires one nonnegative series and a positive finite total.
Title/description/category/series-label limits are 160/1000/200/80 Unicode scalars.
There is no aggregation, imputation, sorting of chart rows or silent row removal.
Raw values retain their numeric representation; other formats are explicit.
Coordinates normalise finite values before subtraction to avoid overflow.

`render_diagram` supports flow/hierarchy nodes and edges, or ordered timeline
events. Limits are 40 nodes/events, 80 edges, 160-character labels,
500-character descriptions and 80-character ASCII identifiers. Duplicate IDs,
dangling edges and hierarchy cycles are rejected. Flow cycles are supported.
The local layout collapses strongly connected components before assigning layers;
cycle members receive deterministic successive layers. Timeline sorting is stable
on the supplied numeric order and requires no calendar date.

`render_explainer` supplies native `sequence`, `comparison` and `state_board`
representations for arrays, indexing, ranges, iteration, ownership and changing
conceptual state. The client provides local step controls and semantic roles.
Diagrams remain for genuine graph relationships, hierarchies and timelines.
Native tools are preferred when adequate; the existing sandboxed Artifact route
remains available for bespoke interactions beyond the bounded grammar.
[The explainer contract and fixtures](VISUAL_EXPLAINERS.md) define bounds,
accessibility, theme behaviour and migration compatibility.

`present_learning_activity` supports question, exercise and checkpoint kinds.
Short text has no choices field; multiple choice has 2–6 distinct choices. There
are 0–3 hints. Title, prompt, choice and hint limits are 160, 4000, 500 and 1000
characters. The schema rejects correct answers, hidden solutions, grading keys,
private reasoning and all other extra fields.

The existing function argument transport limit remains **64 KiB**, including the
`spec` wrapper. Surface storage is capped at 256 KiB; learning activities are
additionally capped at 64 KiB. The transport bound can therefore reject a chart
before its storage ceiling, without truncating it. Renderers return only surface
identity, kind and created status, never the whole payload.

## Native UI and Study continuation

Charts use Svelte-owned SVG, a local semantic series palette, focus/hover values,
labelled legends and an expandable table generated from exactly the same spec.
Line series also differ by dash pattern. Diagrams use local SVG paths and escaped
text, with a text description of all nodes/edges. Timeline events use native HTML.
No new dependency, CDN, iframe, generated SVG source or model-controlled CSS is
used. Offscreen surfaces defer their renderer until near the viewport; existing
message paging and scroll ownership remain in place. Scroll regions are keyboard
reachable; compact mobile layouts keep scrolling local to a visual/table.

Activities use ordinary native text inputs/radio groups. Hint reveal is sequential
and makes no request. Answers are limited to 16 KiB and submitted as visible
`Answer to “title”:` user messages through the existing generation controller.
The backend verifies the source activity belongs to the conversation. Only Study
is implicit; Visual is not inherited and hosted Web is off for that logical turn,
including retries. Composer drafts and pending selections are preserved when an
activity is answered. Synchronous generation-phase checks and a local submission
latch prevent parallel submissions. No grading or mastery state is introduced.

Valid surfaces are reconstructed as assistant data context on later
requests so feedback can refer to the original activity. They never become system
instructions or re-executed tool calls. Their size contributes to conservative
context preflight. Interrupted assistant prose and provider state remain excluded;
successfully persisted activities can still be answered after interruption.
Existing hosted Web accounting, multiple-turn accounting,
attachments, Artifacts and sandbox boundaries retain their existing mechanisms.

## Verification

Run the normal checks and the complete offline browser suite with Vite running:

```sh
pnpm check
pnpm test:frontend
pnpm format:check
pnpm build
pnpm verify
uv run --with playwright python tests/ui-corrections-qa.py
uv run --with playwright python tests/visual-hardening-qa.py
uv run --with playwright python tests/feature-batch-a-qa.py
uv run --with playwright python tests/feature-batch-b-qa.py
uv run --with playwright python tests/feature-batch-c-qa.py
uv run --with playwright python tests/feature-batch-c1-qa.py
```

The Batch C browser matrix covers all four chart types, three diagram types, both
answer types, hints, menu/chips/files, light/dark themes and 1600, 1366×768, 900,
700, 390 and 320-pixel layouts. Rust fixtures exercise production renderers,
idempotence, tool limits, provenance, branch/cascade behaviour, malformed JSON,
exact hydration query counts and both adapters through local SSE. No paid request
or live database mutation is used. Task-specific evidence and the final file
manifest are recorded under `test-results/feature-batch-c/`.
