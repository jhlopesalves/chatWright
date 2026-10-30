# Personal Chat

A private, single-user chat client for OpenRouter and OpenAI Direct, built with
Tauri 2, Svelte, TypeScript, Rust and SQLite. Current application version: **0.8.1**.

Conversations, assistants, folders, attachments, search indexes and usage records
are stored locally. Inference sends the relevant conversation and attachments to
the selected provider. Provider-hosted web access is available when supported by
the selected model.

## Development

The development baseline is Node **22.23.3**, pnpm **10.17.1** and Rust **1.98.1**.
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
source.

Generated files and local historical notes under `docs/` are ignored. This README
is the repository's maintained entry point. Build outputs and packaged binaries
remain local and do not belong in commits.

## Data and security boundaries

On Linux, application data normally lives under
`${XDG_DATA_HOME:-~/.local/share}/dev.jhonatan.personalchat/`. It includes
`personal-chat.sqlite3` and `attachments/`. Android uses app-private storage.
Existing databases migrate automatically at startup.

**API keys are currently stored as plaintext in SQLite.** The database and
attachments are not encrypted. Credential migration to OS-backed secure storage
remains a pre-1.0 task; protect local data through device and account controls.
Back up the database and attachments together while the application is closed.
Never commit keys, databases, private attachments or signing material, even to a
private repository.

Changing providers can send earlier conversation content and attachments to the
new provider on a subsequent turn. Retention follows that provider's API policy.
OpenAI Direct requests use `store: false`. Usage distinguishes provider-reported
costs, local estimates and unknown amounts; it is not a billing statement.

For smoke tests, use an isolated `XDG_DATA_HOME` and credential-free fixtures so
verification cannot modify the normal application database.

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
