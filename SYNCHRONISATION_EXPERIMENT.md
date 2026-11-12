# Campaign 02B: Ubuntu–Android synchronisation experiment

Status: implemented as an opt-in development experiment, with synthetic data only.
No production Firebase project, provider request, owner database, physical phone
or release signing credential was used.

## Campaign 03A update

The current implementation uses schema 13 and portable **v2**. See
[Campaign 03A](CAMPAIGN_03A.md) for ordering/provenance invariants, conflict rules,
compatibility limits and verification. The opt-in lab remains available with the
same isolation, emulator-only endpoints and release-feature prohibition.

[Campaign 03A.1](CAMPAIGN_03A_1.md) corrects synthetic creation: seed and append
use ordinary local SQLite insertion defaults and ordering triggers in the lab
store; only remote acquisition uses portable import. Repeated seed/append/sync
never relabel existing rows. Local tokens and costs remain absent. The current
native drivers accept optional isolated root/output arguments; Android also has
a `diverge` stage that appends without synchronising. Android stages stop the
synthetic app after capturing the UI, copy its marked lab SQLite/WAL files for
direct verification, and therefore require relaunch before the next stage.

V2 stores portable positions and predecessors, permits equal/non-monotonic RFC
3339 timestamps, imports with `provenance=imported` and `usage_local=0`, and rejects
competing continuations. It never sets branch provenance on an imported message.
V1 JSON and emulator envelopes are rejected explicitly. Use fresh synthetic data
in `synthetic-sync-v2`; old `synthetic-sync-v1` stores remain untouched. Their
causality cannot be reconstructed automatically. No union-based compatibility
merge remains in the current code.

The real emulator regression remains runnable with the tooling below:

```bash
cargo test --locked --manifest-path src-tauri/Cargo.toml \
  --features experimental-sync --lib real_emulators -- --ignored --nocapture
```

For a compatible native sequence, seed/publish Ubuntu (`initial`), retrieve on
Android (`initial`), append Ubuntu (`offline`), publish Ubuntu (`publish`), then
run Android `linear` and Ubuntu `final`. Android `linear` receives Ubuntu's head
**before** appending. For an independent-continuation conflict, append separately
on both stores, publish one, and run the other driver's `conflict` stage. The
Rust emulator regression automates this conflict and proves local/remote
preservation. A rejected conflict requires a future explicit recovery policy.

## Archived Campaign 02B description and evidence

The sections below record the implementation and observations at `af89d74`.
Their schema-12/v1 timestamp union and four-message concurrent-convergence trace
are historical evidence, not current semantics. The old offline union procedure
must now produce an explicit conflict. Current QA drivers use the v2 directory
and include separate compatible-linear and conflict stages.

## Architecture assessment

SQLite schema 12 remains authoritative. `db::open` owns migrations, foreign-key
enforcement and WAL setup. Conversations can reference assistants, folders and
branch ancestry. Messages have globally unique IDs, but the existing history
order is `(created_at,rowid)`; rowids cannot serve as portable ordering keys.
Conversation updates change `updated_at`; message text and metadata can differ
under the same identity. Local deletion cascades through message relations and
removes search documents. Branching copies a prefix with new message IDs and
`history_copy=1`, retaining dependencies while excluding copied usage.

Attachments are separate entities with message links and app-owned filesystem
storage; extraction records/caches and staged files are not transferable text.
Web provenance, citations, tool runs, request modes and Study/Visual surfaces
also carry meaning beyond `messages.content`. Search documents/FTS are derived
by SQLite triggers and should be rebuilt by those triggers, never transported.
Provider keys and preferences live in `settings`; model metadata has its own
cache. Neither table is read by the interchange layer.

The normal desktop database is selected using Tauri `app_data_dir()` and the
legacy `personal-chat.sqlite3` name. Android uses its application sandbox.
With the experimental feature, startup first selects a marked
`synthetic-sync-v1` child directory. It never opens the ordinary database or
ordinary attachments directory. An existing unmarked non-empty lab directory
is rejected. The lab retains the normal database implementation, commands and
message rendering. No migration, signing configuration or production UI file
was changed.

## Portable contract v1

`src-tauri/src/db/portable.rs` defines strict JSON objects with unknown fields
rejected, rather than serialised database rows. Conversation fields are:

| Field                    | Meaning                                                               |
| ------------------------ | --------------------------------------------------------------------- |
| `version`                | Exactly `1`                                                           |
| `id`                     | Canonical UUID                                                        |
| `title`                  | Non-empty UTF-8 text, at most 1,024 bytes                             |
| `providerId`, `modelId`  | Existing provider identity and non-empty model route                  |
| `createdAt`, `updatedAt` | Canonical UTC RFC 3339 with nine fractional digits                    |
| `messages`               | At most 256 complete messages, in strictly increasing timestamp order |

Each message has `id`, `role`, `content`, `status`, `createdAt`, `providerId`
and `modelId`. Roles are `user` or `assistant`; status must be `complete`.
User routes are null; assistant routes are explicit. Content is non-empty and
at most 64 KiB. The complete JSON representation is at most 256 KiB, allowing
headroom within the Firestore document limit. Limits reject the entire payload.
No text is trimmed or truncated during interchange.

Distinct messages with equal timestamps are rejected because the current
SQLite ordering cannot represent their portable order without an additional
decision. Non-canonical timestamps are also rejected, not silently converted.
This deliberately narrow contract supports the synthetic campaign; ordinary
production histories often have accounting, provider state or timestamp forms
that v1 rejects.

Only conversations with no assistant/folder/branch references, default `{}`
generation settings, web off, and neither pinned nor archived are accepted.
Messages with attachments, web metadata, tool runs, request modes, surfaces,
provider continuation state, errors, partial/failed status or any accounting
fields are rejected. Keys, settings, signing material, device paths, staged
attachments, extraction caches and model caches have no contract fields.

Materialisation uses one SQLite transaction, ordinary INSERTs and existing
FTS triggers, with foreign keys enabled and checked before commit. No
`INSERT OR REPLACE` or row deletion is used. Identical rows are left unchanged;
global message-ID collisions roll back the whole import. Incoming messages
are marked `history_copy=1` to avoid inventing usage or unknown-cost events.
**Observed limitation:** the existing UI interprets this flag as branch
provenance and displays “Branched from a previous conversation”. Production
needs a distinct imported-history provenance/accounting design.

## Exchange and transport

`sync_experiment/exchange.rs` depends on a two-operation `SnapshotTransport`
interface: fetch a portable snapshot with an opaque revision, and conditionally
publish a snapshot. `transport.rs` implements it using the existing `reqwest`
dependency. No Rust/JavaScript Firebase SDK or application dependency was added.

The adapter signs in synthetic email/password identities through the Auth
emulator and sends the resulting **user ID token** to Firestore. It never uses
an Admin SDK, service account or provider key. Tokens stay in memory; HTTP
errors omit response bodies and credentials. Endpoints are fixed to
`127.0.0.1` on Ubuntu and `10.0.2.2` on Android, project
`demo-chatwright-sync`, Auth port 9099 and Firestore port 8080. Redirects and
environment proxies are disabled; there is no production fallback.

A document at `users/{uid}/conversations/{conversationId}` contains a versioned
JSON payload. Security Rules allow owner-only get/create/update, require the
bounded envelope, and deny list, delete and all other paths. Rust validates the
full inner contract before persistence. Rules do not parse the opaque JSON or
prevent a malicious owner client from changing its own payload; conflict
handling and validation remain mandatory on every receiving client.

Publication uses `documents:commit` with `currentDocument.exists=false` for
creation or `currentDocument.updateTime` for replacement. A stale revision
causes refetch/merge/retry, bounded to four attempts. The emulator did not
correctly handle timestamp preconditions in the initially tested PATCH query
form (reported base version zero); JSON commit preconditions passed the
explicit stale-writer test.

Metadata except `updatedAt` is immutable for v1. Distinct message IDs are
unioned; identical IDs must have identical fields. Divergence, changed titles
or routes, ordering collisions and oversized unions fail explicitly. The
maximum `updatedAt` is an activity bound, not last-write-wins content selection.
Remote publication and local application are not a distributed transaction.
A remote commit followed by local failure is safe to retry; local application
rechecks current SQLite contents under its transaction. There is no outbox,
background worker, account-management UI, remote deletion or tombstone handling.
Deleting locally can therefore cause restoration on a later sync; this lab is
not a deletion-capable production protocol.

## Activation and reproducibility

The non-default Cargo feature `experimental-sync` adds the lab command, CLI
and an injected developer toolbar. A release build with the feature is a
compile error. The toolbar and synthetic identity strings are embedded from
Rust only in feature builds; they do not enter the normal Vite bundle. Actions
operate on one fixed synthetic conversation, and startup never uploads it.

Install test tooling outside the repository. Firebase CLI 15.35.0 requires
Java 21 (the existing Android build uses its separate Java 17 toolchain):

```bash
npm install --prefix /tmp/chatwright-firebase-tools --no-audit --no-fund firebase-tools@15.35.0
# Set JAVA_HOME/PATH to an isolated Java 21 runtime first.
XDG_CONFIG_HOME=/tmp/chatwright-firebase-config \
FIREBASE_EMULATORS_PATH=/tmp/chatwright-firebase-emulators \
/tmp/chatwright-firebase-tools/node_modules/.bin/firebase emulators:start \
  --project demo-chatwright-sync --only auth,firestore \
  --config experiments/firebase-sync/firebase.json
```

Do not run Firebase login/deploy commands. The configuration binds the
emulators to host loopback. Emulator tokens and HTTP endpoints are development
facilities, not a production authentication/security environment.

```bash
cargo test --locked --manifest-path src-tauri/Cargo.toml db::portable
cargo test --locked --manifest-path src-tauri/Cargo.toml \
  --features experimental-sync --lib real_emulators -- --ignored --nocapture
cargo build --locked --manifest-path src-tauri/Cargo.toml \
  --features experimental-sync --bins
src-tauri/target/debug/sync-lab /tmp/chatwright-client-a seed
src-tauri/target/debug/sync-lab /tmp/chatwright-client-a sync
src-tauri/target/debug/sync-lab /tmp/chatwright-client-b sync
```

For the native desktop test, run `pnpm dev`, then
`/usr/bin/python3 tests/sync-native-qa.py initial`. The script launches only its
own process, isolates XDG paths under `/tmp/chatwright-sync-native`, uses
AT-SPI to press real controls, and closes that process after each stage.
Use `offline` and `final` stages around the Android continuation. Each stage
relaunches the application, also checking persistence.

For Android, create a **fresh** AVD named `chatwright_sync_02b` with the installed
API 36 x86-64 image, dedicated storage and serial `emulator-5580`. A 2 GiB data
partition sufficed. Set the existing SDK/NDK/Java 17 paths explicitly, and unset
`CHATWRIGHT_ANDROID_SIGNING_PROPERTIES` before any Gradle invocation. Do not
source a convenience script that supplies the permanent signing path.

```bash
pnpm tauri android build --debug --apk --target x86_64 --split-per-abi \
  --ci --features experimental-sync -- --locked
# Inspect `adb -s emulator-5580 emu avd name` and `pm path` before installation.
adb -s emulator-5580 install src-tauri/gen/android/app/build/outputs/apk/x86_64/debug/app-x86_64-debug.apk
adb -s emulator-5580 shell am start -W -n dev.jhonatan.personalchat/.MainActivity
uv run --with websocket-client python tests/sync-android-qa.py initial
```

The Android driver refuses other AVD names, uses only the explicit serial,
and forwards the app's debug WebView socket to port 9223. It activates the
real lab controls, then reads the existing Tauri list commands and rendered
message UI. It does not substitute a browser mock for the Android runtime.

To reproduce the measured offline sequence, block only host-emulator Firebase
traffic inside this disposable AVD, using `su 0 iptables -I OUTPUT -d 10.0.2.2
-p tcp --dport PORT -j REJECT` for ports 8080 and 9099. Run Android `offline`,
then desktop `offline`. Remove **those exact two rules** with `-D` in place of
`-I` even if a test fails. Run Android `reconnect`, desktop `final`, then Android
`final`. Never apply this procedure to a physical phone. The desktop offline
stage independently checks a real connection refusal on loopback port 1.

## Demonstrated runtime trace

Conversation: `11111111-1111-4111-8111-111111111111`.
Title: `Campaign 02B synthetic conversation`.
Provider/model: `openai` / `synthetic-no-inference` (no inference was called).

| Step                                                     | Ubuntu messages | Android messages | Evidence                                              |
| -------------------------------------------------------- | --------------: | ---------------: | ----------------------------------------------------- |
| Ubuntu seed and publish                                  |               2 |                0 | Native GTK controls, SQLite and Firestore             |
| Android retrieve twice                                   |               2 |                2 | Real Android Rust/Tauri commands and rendered history |
| Android Firebase traffic blocked; append and failed sync |               2 |                3 | Emulator firewall plus actual HTTP failure            |
| Ubuntu independent append; simulated connection refusal  |               3 |                3 | Restarted GTK runtime and retained SQLite messages    |
| Remove Android firewall rules; Android sync              |               3 |                3 | Its offline addition reaches Firestore                |
| Ubuntu sync twice                                        |               4 |                3 | Union retained, no duplicates                         |
| Android sync twice                                       |               4 |                4 | Identical ordered message IDs/content                 |

| Message ID                             | Origin          | Role      | UTC timestamp       |
| -------------------------------------- | --------------- | --------- | ------------------- |
| `22222222-2222-4222-8222-222222222222` | Ubuntu initial  | user      | 2026-11-10 10:00:00 |
| `33333333-3333-4333-8333-333333333333` | Ubuntu initial  | assistant | 2026-11-10 10:00:01 |
| `44444444-4444-4444-8444-444444444444` | Ubuntu offline  | user      | 2026-11-10 10:00:02 |
| `55555555-5555-4555-8555-555555555555` | Android offline | user      | 2026-11-10 10:00:03 |

These are fixed synthetic event times, not the wall-clock test execution times.
The Ubuntu store is
`/tmp/chatwright-sync-native/data/dev.jhonatan.personalchat/synthetic-sync-v1/personal-chat.sqlite3`.
The Android store is
`/data/user/0/dev.jhonatan.personalchat/synthetic-sync-v1/personal-chat.sqlite3`
on the fresh emulator. Android reaches host emulators via `10.0.2.2`; no adb
reverse mapping was used for Firebase. Both ordinary chat views rendered the
same history. This is x86-64 Android acceptance, not physical ARM64 acceptance.

Local evidence is in `test-results/sync-campaign/`: domain/integration logs,
per-stage native and Android JSON traces, accessible/visible text, screenshots,
build/signing logs and protected-file hashes. This generated directory remains
Git-ignored. The integration test uses additional random conversation/store
IDs; its evidence is separate from the fixed-ID two-platform trace.

## Verification results

| Scope                            | Result and limits                                                                                                                                                                                                                                                                                                                                                                                                         |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Level A: portable Rust domain    | Seven focused tests passed against independently created temporary SQLite files: strict contract/version checks, duplicate IDs, stable identity/order, exact no-write idempotency, rollback including FTS, dependency rejection, non-billable imports and offline union/conflicts.                                                                                                                                        |
| Level B: real Firebase emulators | Passed using Firebase CLI 15.35.0 and Java 21. Two same-user clients share data; a different user and unauthenticated requests receive 403 for reads/writes. Outside/nested namespaces, listing, deletion and invalid envelopes are denied. Stale publication, divergent same-ID data, invalid inner JSON and retry after a failed SQLite import were exercised. No mocked transport or administrative identity was used. |
| Level C: Ubuntu                  | Real GTK/WebKit Tauri application, developer-button activation through AT-SPI, distinct SQLite store, ordinary chat rendering and restart persistence: passed.                                                                                                                                                                                                                                                            |
| Level C: Android                 | Fresh API 36 x86-64 AVD, packaged debug APK, actual Rust/Tauri IPC, host routing, transport disconnection/reconnection and ordinary chat rendering: passed. No physical phone or ARM64 runtime claim.                                                                                                                                                                                                                     |
| Disabled desktop                 | Normal build started with isolated XDG directories, created its ordinary schema-12 database, and exposed no lab controls or lab directory.                                                                                                                                                                                                                                                                                |
| Disabled Android                 | Normal debug APK started on the same disposable emulator with an empty ordinary conversation store. No lab controls; invoking the lab command returned `Command sync_experiment not found`. The synthetic child store remained separate.                                                                                                                                                                                  |
| Release boundary                 | `cargo check --release --features experimental-sync --lib` failed with the intended development-only compile error. Normal desktop/Android native binaries contained neither the demo-project marker nor synthetic credential string. No release APK was packaged in this campaign.                                                                                                                                       |
| Repository verification          | `pnpm verify` passed: 430 Vitest tests, 12 Node tests and 176 Rust tests; Svelte/TypeScript reported zero errors/warnings. Formatting, normal strict Clippy and frontend production build passed. Feature-enabled strict Clippy also passed.                                                                                                                                                                              |
| Android signing preservation     | All 22 existing signing regression checks passed using disposable credentials. Protected Gradle files, Android configuration and all migrations matched their initial SHA-256 hashes.                                                                                                                                                                                                                                     |

The Android synthetic database was copied **only from the fresh test AVD** after
stopping its app, including its SQLite transaction files. It remained schema 12,
with one conversation, four messages and zero `foreign_key_check` violations.
Its ordered `(id, role, content, created_at)` rows exactly matched the independent
Ubuntu store. SHA-256 of the compact JSON representation of those ordered rows:
`6099ca292ecaefc24d64b4ed1a46b757a5a8be04e0094e02f722955e4a2566f1`.
See `convergence.json`, `desktop-final.json` and `android-final.json` in the evidence
directory. The emulator and development services were stopped after verification;
synthetic evidence and temporary tooling were retained for review.

## Source changes

| Files                                                                          | Responsibility                                                                                                                                |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `src-tauri/src/db/mod.rs`      | Non-default feature, gated startup/command registration, isolated lab path and portable-module registration. No new application dependencies. |
| `src-tauri/src/db/portable.rs`                                                 | Versioned contract, validation, deterministic union, export and transactional import through the existing SQLite infrastructure.              |
| `src-tauri/src/sync_experiment/{mod,exchange,transport}.rs`                    | Synthetic operations, two-method transport boundary and emulator-only Firebase adapter.                                                       |
| `src-tauri/src/bin/sync-lab.rs`                                                | Explicit CLI for the same synthetic operations.                                                                                               |
| `experiments/firebase-sync/{firebase.json,firestore.rules,controls.js}`        | Loopback emulator configuration, user-scoped rules and feature-only developer controls.                                                       |
| `src-tauri/src/db/tests/portable.rs`, `src-tauri/src/sync_experiment/tests.rs` | Domain, safety and real emulator tests.                                                                                                       |
| `tests/sync-native-qa.py`, `tests/sync-android-qa.py`                          | Reproducible native-runtime drivers; `disabled` stages check normal builds.                                                                   |
| `SYNCHRONISATION_EXPERIMENT.md`                                                | Architecture assessment, contract, reproducibility, measured trace, verification, decision record and Campaign 03 recommendation.             |

## Architectural decision record

1. **Firestore is technically viable for this portable subset.** Real REST
   access, user-scoped rules, conditional writes and two-platform materialisation
   worked. This does not validate production throughput, latency, pricing or
   offline Firebase SDK behaviour; SQLite, not an SDK cache, handled offline state.
2. **Production requires a deliberate persistence design.** Add stable portable
   ordering independent of wall-clock ties/SQLite rowids, explicit import
   provenance, durable dirty/revision state, bounded incremental transfer,
   resumable pagination, deletion/tombstone semantics and contract migration.
   Define how native generation/edits/deletion interact with sync, including
   local edits during network requests and interrupted publication.
3. **Conflict decisions remain unresolved.** Decide title/route edits, divergent
   completed messages, concurrent turns, branch ancestry, clock skew, device
   identity and user-visible conflict recovery. Set union proves message-set
   convergence, not the semantic correctness of interleaved dialogue threads.
4. **Dependencies need their own versioned contracts.** Assistants/folders need
   identity, update/deletion and dependency ordering rules. Attachments need
   content addressing, integrity verification, quotas, resumable blob transfer,
   lifecycle/garbage collection and device-local path reconstruction. Web/tool/
   surface provenance cannot simply be discarded when extending the subset.
5. **Other transports remain possible.** The portable Rust types and SQLite
   materialisation have no Firebase types; snapshot revisions are opaque. A
   future transport must honour conditional publication or provide equivalent
   conflict protection. No Drive integration or generic plugin framework exists.
6. **Privacy, cost and security require explicit decisions.** Production cloud
   storage would expose plaintext conversation text and metadata to the service
   unless end-to-end encryption is designed. Account/token storage, revocation,
   rules validation, abuse controls, retention/export/deletion and key recovery
   require separate work. Full-document transfers amplify writes/bandwidth and
   contention; measure incremental designs before selecting a paid service.
   Encryption and key migration were not added incidentally. Existing plaintext
   provider keys remain a separate alpha limitation and never enter this protocol.

## Campaign 03 recommendation

Keep synthetic data and explicit foreground synchronisation. Implement one
schema-compatible evolution for stable message ordering and imported-history
provenance, with schema-12 migration fixtures and native rendering/usage tests.
Add a durable sync ledger/outbox with retry and remote-revision tests, and define
one explicit conflict-review path for changed metadata/same-ID content. Retain
Firestore emulators as the acceptance environment. Defer real accounts/cloud
resources, background work, deletion propagation, attachments and relationship
transfer until their contracts, privacy model and operational limits are agreed.

## Primary references

- [Authentication emulator and unsigned test tokens](https://firebase.google.com/docs/emulator-suite/connect_auth)
- [Firestore emulator and Android host routing](https://firebase.google.com/docs/emulator-suite/connect_firestore)
- [REST authentication: user ID tokens use Security Rules](https://firebase.google.com/docs/firestore/use-rest-api)
- [REST commit](https://firebase.google.com/docs/firestore/reference/rest/v1/projects.databases.documents/commit)
- [Write preconditions](https://firebase.google.com/docs/firestore/reference/rest/v1/Write)
