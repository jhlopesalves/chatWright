# ChatWright

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="public/branding/chatwright-lockup-dark.svg">
  <img src="public/branding/chatwright-lockup-light.svg" alt="ChatWright — Facing Quotations identity" width="312" height="64">
</picture>

Previously known as **Personal Chat**. The visible name and icon have changed;
existing conversations, attachments, settings and credentials keep the same storage
identity. The repository, development commands and package names remain unchanged.

A private, single-user chat client for OpenRouter and OpenAI Direct, built with
Tauri 2, Svelte, TypeScript, Rust and SQLite. Current application version: **0.8.1**.

Conversations, assistants, folders, attachments, search indexes and usage records
are stored locally. Inference sends the relevant conversation and attachments to
the selected provider. Provider-hosted web access is available when supported by
the selected model.

## Development

The development baseline is Node **22.23.3**, pnpm **10.17.1** and Rust **1.99.0**.
Node and Rust versions are recorded in `.nvmrc` and `rust-toolchain.toml`; pnpm is
selected by the `packageManager` field. Install the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.
Ubuntu also requires the WebKitGTK development libraries listed there.

```sh
nvm install
nvm use
corepack enable
pnpm install --frozen-lockfile
pnpm tauri dev
```

`nvm` is optional if the pinned Node version is already available. Rustup reads the
project toolchain file and installs Rustfmt and Clippy with the selected compiler.
The development server uses port **1420**. Run only one development session per
checkout.

Open **Settings → Providers** to configure an OpenRouter API key, an OpenAI API
key, or both, then refresh the model catalogue. Each provider has an independent
key, catalogue and usage history. Automated tests use fixtures and make no paid
provider requests.

## Commands

| Command                                                | Purpose                                                                                |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| `pnpm tauri dev`                                       | Start the desktop application with source watching.                                    |
| `pnpm verify`                                          | Run all frontend and Rust checks.                                                      |
| `pnpm verify:frontend`                                 | Check types, run Node/Vitest tests, check formatting and build the frontend.           |
| `pnpm verify:rust`                                     | Check Rust formatting, compile, run Clippy and execute tests with locked dependencies. |
| `pnpm format`                                          | Format maintained frontend code, tests and supported configuration files.              |
| `cargo fmt --all --manifest-path src-tauri/Cargo.toml` | Format Rust source.                                                                    |
| `pnpm build:desktop`                                   | Build the native release executable without packaging.                                 |
| `pnpm tauri build`                                     | Build desktop installers for the host platform.                                        |

`pnpm build` builds only the frontend. Normal browser development lacks the native
Tauri commands; use the offline harness at `/tests/qa.html` while the development
server is running to inspect fixture-backed application behaviour.

CI runs frontend verification and Linux native verification on pushes and pull
requests. Both use the checked-in lockfiles. Workflow actions are pinned to commit
SHAs; Dependabot proposes grouped weekly updates for Node, Rust and workflows.

## Source layout

| Location                      | Responsibility                                                               |
| ----------------------------- | ---------------------------------------------------------------------------- |
| `src/components/`             | Svelte interface components.                                                 |
| `src/lib/`                    | Frontend API bridge, domain types, conversation state and rendering helpers. |
| `src/styles/`                 | Shared appearance, layout and responsive styles.                             |
| `src-tauri/src/commands/`     | Native command handlers exposed to the frontend.                             |
| `src-tauri/src/db/`           | SQLite connection/migrations and domain persistence modules.                 |
| `src-tauri/src/state.rs`      | Shared application state.                                                    |
| `src-tauri/src/generation.rs` | Generation lifecycle, cancellation and deletion coordination.                |
| `src-tauri/src/providers/`    | Provider request builders, streaming and model metadata.                     |
| `src-tauri/migrations/`       | Ordered, existing database migrations.                                       |
| `src-tauri/gen/android/`      | Maintained Android project configuration, source and Gradle wrapper.         |
| `tests/`                      | Frontend regression tests, fixture data and offline browser harnesses.       |
| `.github/`                    | Verification workflow and dependency-update configuration.                   |

The frontend invokes stable command names through `src/lib/api.ts`. Rust command
handlers coordinate persistence, attachments and providers. The database module
re-exports its existing interface; splitting its implementation does not change
the schema or command payloads. Keep migration SQL unchanged when reorganising
source. Regression tests cover reservation and cancellation, atomic Settings
saves, and migration compatibility.

This README is the repository's maintained entry point. Build outputs and packaged
binaries remain local and do not belong in commits.

The launcher artwork master is `public/branding/chatwright-icon.svg`. Regenerate
the maintained desktop and Android icon formats with
`python design/chatwright/regenerate.py`, then validate their geometry, colour and
transparency with `uv run tests/branding-icons.py`. The validation writes its
inspection HTML and images under `.internal/test-results/branding/`.
Use `python design/chatwright/regenerate.py --check` to verify the exports without
replacing them. The generator normalises ICNS resource order for repeatable output.

## Data and security boundaries

On Linux, application data normally lives under
`${XDG_DATA_HOME:-~/.local/share}/dev.jhonatan.personalchat/`. It includes
`personal-chat.sqlite3` and `attachments/`. Android uses app-private storage.
Existing databases migrate automatically at startup. The branding pass preserves
`dev.jhonatan.personalchat`, `personal-chat.sqlite3`, attachment paths and existing
browser preference keys; it introduces no data migration.

**API keys are currently stored as plaintext in SQLite.** The database and
attachments are not encrypted. Credential migration to OS-backed secure storage
remains a pre-1.0 task; protect local data through device and account controls.
Back up the database and attachments together while the application is closed.
Never commit keys, databases, private attachments or signing material, even to a
private repository.

Changing providers can send earlier conversation content and attachments to the
new provider on a subsequent turn. Switching provider in a saved, non-empty
conversation requires confirmation before the choice is saved. Empty/unsent
conversations and model changes within one provider need no confirmation.
Retention follows that provider's API policy.
OpenAI Direct requests use `store: false`. Usage distinguishes provider-reported
costs, local estimates and unknown amounts; it is not a billing statement.

For smoke tests, use an isolated `XDG_DATA_HOME` and credential-free fixtures so
verification cannot modify the normal application database.

## Rich inputs and local tool foundation

The explicit extension allow-list is shared by Rust and TypeScript in
`src/lib/attachment-types.json`. TXT and Markdown retain their text pathway;
CSV/TSV, JSON/JSONL/NDJSON, YAML, TOML, XML, HTML/CSS, JavaScript/TypeScript,
Python/R/SQL/Rust, shell, C/C++, Java/Kotlin and Go files now use it too.
Extensions are case-insensitive. Rust validates UTF-8, rejects NUL bytes and
limits text files to **2 MiB**. Text-like files do not require provider-native
file support. File contents are input data and are never executed.

DOCX, XLSX, XLS and PPTX keep their original UUID-named, SHA-256-checked binary.
Ingestion additionally produces complete canonical text, persisted once in
`attachment_extractions`. DOCX retains paragraph/heading order and table cells;
workbooks retain visible worksheet order, names and cell coordinates from A1;
PPTX follows presentation relationships for slide order and shape paragraphs.
Workbook cells escape backslashes, tabs, carriage returns and newlines. Cached
formula values are preferred; a formula without a cached value is represented
as `=formula`. No calculation engine, rendering, OCR or external fetch is used.
Speaker notes are omitted. Legacy DOC/PPT and macro-enabled OOXML extensions are
not accepted.

The original-file ceiling remains **10 MiB**, with **8 files per message** and
**20 MiB combined/replayed original bytes**. Extraction is complete-or-fail at
**2 MiB of UTF-8 per attachment**. ZIP processing checks actual expansion, CRC,
paths, duplicates, encryption and XML, with at most 2,048 entries, 16 MiB per
entry and 64 MiB aggregate expansion. Workbook bounds are 128 sheets,
100,000 rows, 1,024 columns and 1,000,000 rectangular cells across sheets;
presentations allow at most 512 slides. XLS container/BIFF records and XLSX
shared-string counts/dimensions are checked before eager allocation. Focused
Rust dependencies are `zip` (containers), `quick-xml` (XML), `calamine`
(workbook values/formulas) and `cfb` (legacy XLS preflight).

Provider preparation reads extraction lengths before loading text, then applies
the existing conservative context guard. Valid stored files may still exceed a
model's allowance; no inference input is silently shortened. Extractions load
in two relation queries independent of attachment count. Office previews use the
persisted text and explicitly label any preview limited to 65,536 characters.
The original binary and the complete extraction remain available locally.

Migration **009** extends attachment kinds, rebuilds the existing search triggers
and creates extraction persistence without changing attachment IDs/references.
Migration **010** adds cascading `message_tool_runs` and an accounting-uncertainty
flag. Migration **011** adds request-mode provenance and native response surfaces.
Migration **012** admits native explainers while preserving all existing surface rows.
UI message hydration uses **nine SELECTs** per non-empty selection, including one
ordered query each for tool runs, modes and surfaces. Generation loads complete
replay history with **four SELECTs**, omitting presentation-only diagnostics. Branches copy their metadata
with new row IDs and retain non-billable history semantics.

`AppState` owns the production `ToolRegistry` catalogue; each request receives
only the functions selected by its typed Study/Visual policy. Ordinary requests
advertise no local functions. Registered functions have
bounded names, descriptions and self-contained object schemas. The deliberately
small strict-schema vocabulary supports typed/nullable properties, nested
objects/arrays, enums and bounded nested alternatives; registration rejects unsupported vocabulary and
references. Executors return cancellable futures with structured JSON output
and receive conversation/message identity and explicit attachment permissions.
The deterministic `test_echo` executor exists only under `cfg(test)`.

The provider-neutral loop allows six tool rounds, eight calls in total and four
calls per round, executed sequentially. A third identical canonical call ends
the loop. Arguments are limited to 64 KiB and outputs to 256 KiB; invalid calls
produce structured errors without dispatch. Tool-request text stays buffered;
only the final answer enters the visible assistant message. Stop interrupts
streaming/execution and prevents further requests. Tool provenance survives a
later provider failure and appears only inside Request details.

The OpenAI adapter uses Responses function calls and explicit function outputs
with `store: false`, retaining reasoning items only for the internal sequence.
The OpenRouter adapter reconstructs indexed `delta.tool_calls` and continues
with assistant/tool messages. Function support is conservatively gated by
explicit documented OpenAI annotations or OpenRouter `supported_parameters`.
Hosted Web keeps its provider execution path; mixed requests preserve both tool
sets. Protocol references: [OpenAI function calling](https://developers.openai.com/api/docs/guides/function-calling)
and [OpenRouter tool calling](https://openrouter.ai/docs/guides/features/tool-calling).

Usage sums all provider turns, with each request estimated separately at its own
pricing/context tier. Known cost and token subtotals retain explicit uncertainty
when any request omits accounting. The existing request ID denotes the final
provider request; each tool run retains its originating request ID. Unfinished
assistant prose and provider state stay out of later history; validated native
surfaces remain available as data context. Retries do not replay internal tools.
Python/Pyodide, subprocesses, generated files and arbitrary code execution remain
outside this batch.

Offline tests include synthetic Office containers/BIFF records, local HTTP/SSE
fixtures, tool limits/cancellation/accounting, persistence/branching and UI
fixtures. With Vite running, `uv run --with playwright python
tests/feature-batch-b-qa.py` checks selection, extracted previews and tool details
in Chromium at desktop/mobile widths. These fixtures make no paid requests;
they do not establish live vendor-model interoperability or Android behaviour.

## Chat interactions

The composer **+** menu contains Add files, Study, Visual and Web. Study and
Visual apply to one accepted turn and can be combined. Visual enables native
charts, diagrams and interactive sequence/comparison/state-board explainers;
Study enables structured questions, exercises, checkpoints and
progressive hints. Activity answers become ordinary visible Study turns.

Paste screenshots or copied images into the focused composer with Ctrl/Cmd+V.
Images use the same preview, removal, limits and model compatibility checks as
file selection. Ordinary text paste keeps its normal behaviour.

A completed assistant message containing a fenced `html` or `htm` block offers
**Open Artifact**. Preview, Code and Console share one responsive workspace.
Opening or switching an Artifact loads its source without executing JavaScript.
Code edits stay in memory; explicit **Run** executes the current editor contents,
rebuilds the preview and clears its console. **Reset** releases the running preview
and restores the assistant source; choose **Run** again to execute it. Exactly one HTML
block can share the message's CSS/JavaScript fences. Multiple HTML blocks remain
independent candidates. Closing or switching releases the preview Blob URL.

Visual mode keeps native charts, diagrams and explainers preferred. For bespoke
Artifacts, its shared request policy specifies offline browser-native code,
unambiguous HTML/CSS/JS fences, persistent objects and purposeful transitions,
responsive layout, playback controls, reduced motion and keyboard access.

Artifacts run only in a Blob iframe with `sandbox="allow-scripts"`, an opaque
origin and a separate restrictive CSP. External resources, network connections,
frames, forms, popups and parent navigation are blocked. The main application CSP
configuration is unchanged. Blob documents inherit the creator's CSP, so
`index.html` supplies Tauri's per-response script nonce to preview construction;
the main document does not gain unsafe-inline or eval permission. Inline event
attributes become ordinary sandbox script handlers so they can carry that nonce.
The Artifact CSP independently rejects external script sources, even with a
nonce. Console messages require active-frame identity and run identity; values,
message rate and retained history are bounded. This is a frontend preview, with
no native command, filesystem or persistent workspace interface. This isolates
authority; it does not provide hard CPU or memory resource isolation.

Use a user message's **Edit** action to edit its text inline. Escape cancels;
Ctrl/Cmd+Enter submits. Submission creates a branch with the exact earlier
history, the edited user turn and the original attachment references, then uses
the normal persisted-turn generation/retry path. The original conversation is
unchanged. The native `branch_conversation` command accepts an optional
`editedContent` argument; ordinary branching retains its inclusive-prefix
contract. Both operations are transactional and retain the existing provenance
and title convention. The Batch A Artifact and edited-branch implementation
introduced no database migration or persistent Artifact storage.

With `pnpm dev` running, verify browser interactions without native data or paid
requests:

```sh
uv run --with playwright python tests/ui-corrections-qa.py
uv run --with playwright python tests/visual-hardening-qa.py
uv run --with playwright python tests/feature-batch-a-qa.py
```

The Batch A harness exercises real Chromium image paste, both themes, side and
overlay layouts, edited branching, Blob cleanup and sandbox probes under a
release-equivalent inherited CSP. Screenshots and results go to `.internal/test-results/`.

The authored motion fixture at `tests/qa.html?batch=artifact` tests centroid
movement, draggable and keyboard-operated points, playback, deterministic Reset,
resizing and reduced motion. A second response probes offline CSS/JS execution
and blocked remote resources. These fixtures are never sent to a model. Run
their browser acceptance checks using an existing Playwright installation:

```sh
PLAYWRIGHT_MODULE=/path/to/playwright/index.mjs node tests/artifact-motion-qa.mjs
PLAYWRIGHT_MODULE=/path/to/playwright/index.mjs node tests/provider-switch-qa.mjs
```

The same installation runs `tests/branding-qa.mjs`,
`tests/chatwright-redesign-qa.mjs` and `tests/visual-foundations-qa.mjs`. Generate
the icon proofs before the branding check. JavaScript checks accept `QA_OUTPUT`
and Python checks accept `--output`; their defaults are under
`.internal/test-results/`. `QA_ICON_PROOFS` overrides the branding check's input
HTML path when the icon proofs were generated elsewhere.

The harness measures actual CSS transition midpoints and retains start, middle
and end screenshots, a playback recording and results in
`.internal/test-results/artifact-motion/`. No project dependency is added for this QA.

## Android

Install the JDK, Android SDK/NDK and Rust targets described in the
[Tauri Android prerequisites](https://v2.tauri.app/start/prerequisites/#android),
then build an ARM64 debug APK:

```sh
pnpm tauri android build --debug --apk --target aarch64
```

Native project source and the Gradle wrapper are tracked. Tauri regenerates its
bindings and build integration files. Machine-specific SDK paths, signing keys,
shared libraries, caches and APK outputs are ignored.

Android build and device verification require a separate available toolchain.
Linux CI does not establish Android or other desktop-platform compatibility.

## Git workflow

Use short-lived branches for substantive changes and focused Conventional
Commits. Pull requests are optional for this single-maintainer repository. Run
`pnpm verify` before pushing and inspect the resulting CI checks. Dependency
updates are reviewed changes; neither Dependabot nor CI publishes releases.
