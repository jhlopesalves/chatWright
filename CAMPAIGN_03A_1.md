# Campaign 03A.1: final correctness and acceptance

Reviewed baseline: `30b78f36df899d0974cd43707278e5b760f03047`.
The working tree was clean at campaign entry. Acceptance verification completed
before the owner authorised the direct-main delivery recorded below.
Evidence uses fresh synthetic stores only, under `test-results/campaign-03a1/`.

## Findings and corrections

| Finding                                    | Cause                                                                                                                                                                 | Correction                                                                                                                                                                                                                                                                                                                                                        | Regression evidence                                                                                                                             |
| ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Lost historical context                    | Deleting a source before schema 13 nullifies both branch references. Migration correctly retains `legacy_unknown`, but the header recognised only confirmed branches. | One neutral notice above loaded historical content: “Historical content; origin unconfirmed. Excluded from local request usage.” No provenance rewrite. Confirmed branch copies without ancestry say their source is unavailable; a “Branched from” relationship requires surviving ancestry. Imported and ordinary local content do not acquire a branch notice. | Actual schema-12 source deletion, normal migration and reopen; rendered Svelte cases; two normal-release GTK launches.                          |
| Synthetic local writes recorded as imports | Lab seed and append called remote-acquisition `portable::apply`.                                                                                                      | Feature-only lab inserts synthetic text transactionally through existing SQLite defaults and ordering/FTS triggers. Fixed IDs make actions repeatable; transactionally validated export bounds and identity checks reject invalid appends. Seed/repeat never relabel existing acquired records.                                                                   | Independent SQLite stores and reopen, seed rollback and ID-collision tests, Auth/Firestore emulator exchange, native Ubuntu and Android traces. |
| Optional persisted metadata                | TypeScript accepted messages lacking acquisition/accounting metadata; `usageLocal !== false` implied local billing when absent.                                       | Require `position`, nullable `predecessorId`, `provenance`, `usageLocal`. Production frontend constructs no unsaved `Message`; stream overlays retain the persisted record. Billing requires explicit eligible local/legacy metadata; malformed missing fields get an unavailable-metadata explanation.                                                           | Svelte/TypeScript check and rendered tests deleting each acquisition/accounting field despite the static contract.                              |

`portable::apply` still assigns imported/0 only to incoming suffix rows and leaves
existing acquisition metadata untouched. Portable v2 has no acquisition or usage
ownership fields. Conflict, prefix, size and unsupported-state validation are
unchanged. The sole portable-module change exposes its existing validated read
inside the crate, allowing the lab to reuse it within its insertion transaction.
No general-purpose local message repository was added. The existing confirmed
copied-prefix date annotation is retained.

The lab retains the existing synthetic-only directory, marker and symlink guards,
fixed emulator endpoints, development feature gate and release compile guard.
No provider calls are made. Local synthetic rows retain usage eligibility but
have null token and monetary columns. The synthetic assistant can contribute one
unknown-cost response on its originating installation under the existing Usage
rules; it creates no monetary charge and is excluded on receivers.

## Migration verification

The added Rust regression creates a source and copied branch in frozen schema
12, deletes the source with foreign keys enabled, verifies both ancestry fields
are null, and upgrades via `db::open`. It compares every surviving original
message column, checks tied-timestamp order, positions/predecessors, zero branch
usage despite retained historical token/cost fields, unknown provenance and
null ancestry on both opens. The existing comprehensive fixture separately keeps
a surviving source and verifies `branch_copy`, dependent tables, usage, FTS,
pagination, integrity and migration rollback.

The normal release GTK harness independently creates ordinary legacy history,
a confirmed branch, and an orphan made by actual pre-migration deletion. On two
process launches it checks ordered text, truthful header/details, unchanged
records, schema 13, integrity and foreign keys. Screenshots and accessibility
text are in [native evidence](test-results/campaign-03a1/native/results.json),
including the [orphan notice](test-results/campaign-03a1/native/launch-1-orphan.png).
Migration 013 is byte-for-byte unchanged. No schema correction was necessary.

## Native provenance verification

The compatible trace uses `/tmp/chatwright-03a1-linear-desktop` and a fresh API 36
x86-64 AVD named `chatwright_sync_02b`, serial `emulator-5580`, with its own
`/tmp/chatwright-03a1-linear-avd` storage. GTK actions use AT-SPI; Android actions
use its actual debug WebView and Tauri IPC into Rust. No browser fixture replaces
either application. Both communicate with local Auth/Firestore emulators under
`demo-chatwright-sync`. Android reaches host loopback through `10.0.2.2`, as in
[Firebase's emulator guidance](https://firebase.google.com/docs/emulator-suite/connect_firestore).

Full identities used below:

- Q: `22222222-2222-4222-8222-222222222222`
- R: `33333333-3333-4333-8333-333333333333`
- U: `44444444-4444-4444-8444-444444444444`
- A: `55555555-5555-4555-8555-555555555555`

| Message ID | Position | Predecessor | Ubuntu provenance / usage eligibility | Android provenance / usage eligibility | After compatible sync       | After process restart |
| ---------- | -------- | ----------- | ------------------------------------- | -------------------------------------- | --------------------------- | --------------------- |
| Q          | 0        | null        | local / 1                             | imported / 0                           | Same identity/content/order | Unchanged on both     |
| R          | 1        | Q           | local / 1                             | imported / 0                           | Same identity/content/order | Unchanged on both     |
| U          | 2        | R           | local / 1                             | imported / 0                           | Same identity/content/order | Unchanged on both     |
| A          | 3        | U           | imported / 0                          | local / 1                              | Same identity/content/order | Unchanged on both     |

Ubuntu seeds/publishes Q,R; Android receives twice. Ubuntu appends U and exercises
refused-socket failure before explicitly publishing. Android receives U before
locally appending/publishing A. Ubuntu receives A, repeats sync, closes and
restarts. Android also restarts its actual application process and repeats sync.
All four rows retain null tokens/costs. Direct SQLite records, rather than IPC
alone, prove the installation metadata: Ubuntu is queried read-only and Android
is stopped before its marked synthetic DB/WAL pair is copied with `run-as`.
The [comparison](test-results/campaign-03a1/linear/comparison.json) checks portable
fields match and both complete record sets are unchanged after restart.

The divergent trace uses separate fresh desktop and AVD stores, with a fresh
emulator service process; the linear stores/evidence are retained. Both acquire
the same Q,R head, then append independently without synchronising. Ubuntu
publishes its continuation; Android explicitly rejects the differing position-2
continuation on repeated attempts. Ubuntu can still synchronise with its own
published head; that does not imply it has acquired Android's conflicting head.

| Store   | Own continuation | Position / predecessor | Acquisition / eligibility | Observed conflict result                          |
| ------- | ---------------- | ---------------------- | ------------------------- | ------------------------------------------------- |
| Ubuntu  | U                | 2 / R                  | local / 1                 | Q,R,U remains intact; A absent                    |
| Android | A                | 2 / R                  | local / 1                 | Explicit conflict; Q,R,A remains intact; U absent |

Four Android sync attempts across two application processes explicitly rejected
the conflict. Full SQLite record sets on both installations were unchanged after
restart, including each local continuation and its eligibility. The direct
[conflict comparison](test-results/campaign-03a1/conflict/comparison.json) and
[Android error trace](test-results/campaign-03a1/conflict/restart/android-conflict.json)
record these outcomes. No combined Q,R,U,A dialogue is constructed in this case. The linear and
conflict A records intentionally have different predecessors: they belong to
separate disposable experimental universes, never reconciled with each other.

## Verification results

| Check / command                                                                                                                 | Result                                                                                                                                                                                             | Evidence                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pnpm verify`                                                                                                                   | Passed: 12 Node, 440 Vitest and 186 Rust tests; zero Svelte/TypeScript errors or warnings; formatting, normal Clippy, frontend build and Cargo check passed.                                       | [Final log](test-results/campaign-03a1/verify.log)                                                                                                                                                                                                                   |
| `pnpm exec vitest run tests/rich-messages.test.ts tests/staged-render.test.ts tests/polish.test.ts tests/web-rendering.test.ts` | 117 passed.                                                                                                                                                                                        | [Focused frontend](test-results/campaign-03a1/frontend-focused.log)                                                                                                                                                                                                  |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib db::`                                                           | 54 passed, including migration, accounting, pagination, branching, hydration and portable rollback/validation/conflict tests.                                                                      | [Persistence](test-results/campaign-03a1/persistence-tests.log)                                                                                                                                                                                                      |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --features experimental-sync --lib`                                   | 190 passed; 2 emulator-only tests ignored here and run separately below.                                                                                                                           | [Feature tests](test-results/campaign-03a1/feature-tests.log)                                                                                                                                                                                                        |
| Same command filtered to `real_emulators -- --ignored --nocapture`                                                              | Both tests executed and passed against real Firebase Auth/Firestore emulators: local/remote acquisition, compatible exchange, divergent heads, stale writes, access boundaries and rollback/retry. | [Emulator tests](test-results/campaign-03a1/emulator-tests.log)                                                                                                                                                                                                      |
| `cargo clippy --locked --all-targets --features experimental-sync --manifest-path src-tauri/Cargo.toml -- -D warnings`          | Passed.                                                                                                                                                                                            | [Feature Clippy](test-results/campaign-03a1/feature-clippy.log)                                                                                                                                                                                                      |
| `pnpm build:desktop`                                                                                                            | Normal optimised Linux executable built.                                                                                                                                                           | [Desktop build](test-results/campaign-03a1/desktop-build.log)                                                                                                                                                                                                        |
| `cargo build --locked --manifest-path src-tauri/Cargo.toml --features experimental-sync --bins`                                 | Native development lab and CLI built.                                                                                                                                                              | [Lab build](test-results/campaign-03a1/lab-desktop-build.log)                                                                                                                                                                                                        |
| `pnpm tauri android build --debug --apk --target aarch64 x86_64 --split-per-abi --ci -- --locked`                               | Both normal debug APKs built.                                                                                                                                                                      | [Android normal build](test-results/campaign-03a1/android-normal-build.log)                                                                                                                                                                                          |
| `pnpm tauri android build --debug --apk --target x86_64 --split-per-abi --ci --features experimental-sync -- --locked`          | Development lab debug APK built and executed.                                                                                                                                                      | [Android lab build](test-results/campaign-03a1/android-lab-build.log)                                                                                                                                                                                                |
| `cargo check --locked --release --features experimental-sync --manifest-path src-tauri/Cargo.toml`                              | Expected failure at the explicit development-only compile guard.                                                                                                                                   | [Release guard](test-results/campaign-03a1/release-feature-guard.log)                                                                                                                                                                                                |
| `/usr/bin/python3 tests/message-identity-native-qa.py`                                                                          | Two actual normal-release GTK launches; ordinary legacy, orphan and surviving branch cases passed. Integrity ok; no foreign-key violations.                                                        | [Native result](test-results/campaign-03a1/native/results.json)                                                                                                                                                                                                      |
| `/usr/bin/python3 tests/sync-native-qa.py STAGE ROOT OUTPUT`                                                                    | Actual GTK linear `initial,offline,publish,final,final` stages passed; divergent `initial,offline,publish,publish` stages passed. Final repeated stages start new processes.                       | [Linear SQLite comparison](test-results/campaign-03a1/linear/comparison.json), [conflict comparison](test-results/campaign-03a1/conflict/comparison.json)                                                                                                            |
| `uv run --with websocket-client python tests/sync-android-qa.py STAGE OUTPUT`                                                   | Actual Android linear `initial,linear,final` stages passed; divergent `initial,diverge,conflict,conflict` stages passed. Normal debug `disabled` passed with command-not-found and no lab UI.      | [Restarted Android linear](test-results/campaign-03a1/linear/restart/android-final-sqlite.json), [restarted conflict](test-results/campaign-03a1/conflict/restart/android-conflict-sqlite.json), [disabled](test-results/campaign-03a1/linear/android-disabled.json) |
| Python compilation of the three native drivers; `git diff --check`                                                              | Passed.                                                                                                                                                                                            | Source/runtime evidence above                                                                                                                                                                                                                                        |

Initial harness runs exposed concurrent synthetic-account creation, a test lock
held through a nested read, foreign-key PRAGMA placement in a Python fixture,
WebKit/AT-SPI startup/navigation readiness and Android's app-data/CDP readiness.
These were corrected before the passing runs; no production transport or
conflict validation was relaxed. One full frontend run under concurrent AVD,
GTK and Rust load timed out the unchanged 1,000-message rendering test at about
6.2 seconds (439 passed, one failed). The failed log is retained as
[concurrent-run evidence](test-results/campaign-03a1/verify-concurrent-runtime-timeout.log).
Final acceptance uses the complete rerun after stopping runtime services.

The normal Android APKs and the development APK are retained separately under
`test-results/campaign-03a1/apks/`. Hashes, source inventory and runtime store
locations are recorded in the [manifest](test-results/campaign-03a1/manifest.json).
No signed Android release was built or installed. No physical ARM64, OEM WebView,
production Firebase or paid/live-provider runtime test was attempted.

## Changed-file inventory

| File                                                   | Reason                                                                                                                                                 |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `src/App.svelte`                                       | Single historical-context notice and truthful source relationship.                                                                                     |
| `src/components/ChatMessage.svelte`                    | Explicit billing eligibility and absent-metadata safeguard.                                                                                            |
| `src/lib/types.ts`                                     | Four required persisted-message fields only.                                                                                                           |
| `src-tauri/src/db/portable.rs`                         | Reuse validated read under the lab's transaction.                                                                                                      |
| `src-tauri/src/sync_experiment/mod.rs`                 | Development-only local seed/append; existing persistence triggers.                                                                                     |
| `src-tauri/src/sync_experiment/tests.rs`               | Acquisition, restart, conflicts, atomic seed and stable-ID regressions; real emulator cases. Serialise synthetic account setup between emulator tests. |
| `src-tauri/src/db/tests/message_identity_migration.rs` | Actual schema-12 source deletion and orphan migration/reopen.                                                                                          |
| `tests/rich-messages.test.ts`                          | Header cases and missing-metadata billing regressions; complete root fixture.                                                                          |
| `tests/web-fixtures.ts`                                | Required metadata on shared persisted fixture.                                                                                                         |
| `tests/polish.test.ts`                                 | Required metadata on its standalone persisted fixture.                                                                                                 |
| `tests/app-navigation.test.ts`                         | Required metadata on its standalone persisted fixture.                                                                                                 |
| `tests/message-identity-native-qa.py`                  | Normal-release historical/branch/orphan migration and restart evidence.                                                                                |
| `tests/sync-native-qa.py`                              | Isolated root/output arguments, process/readiness handling, full SQLite provenance/order inspection and repeated conflict attempts.                    |
| `tests/sync-android-qa.py`                             | Per-origin expectations, independent divergence stage, WebView readiness and stopped-store SQLite inspection.                                          |
| `CAMPAIGN_03A.md`                                      | Link to superseding final acceptance evidence; retain historical report.                                                                               |
| `SYNCHRONISATION_EXPERIMENT.md`                        | Document corrected local acquisition and current driver lifecycle.                                                                                     |
| `CAMPAIGN_03A_1.md`                                    | This findings, inventory, evidence and acceptance report.                                                                                              |

No changes outside these implementation, regression, runtime-harness and campaign
documentation surfaces are required. Local logs, screenshots, copied synthetic
databases and APKs are ignored evidence, not committed application data.

## Residual risks and recommendation

No unresolved Campaign 03A correctness defect was found in this pass. Recommend
closing Campaign 03A after review of these corrections; Campaign 03B can
begin its separately scoped design and implementation. This recommendation rests
on actual normal-release migration rendering, native Ubuntu–Android compatible
and conflict traces, direct SQLite inspection and restart evidence as well as
automated checks.

Android runtime evidence is API 36/x86-64 on the dedicated emulator. ARM64 was
compiled, not executed; physical devices, OEM WebViews and live providers were
outside scope. Those limits do not imply physical-device acceptance.

Previously created lab rows with imported acquisition are deliberately not
rewritten: acquisition metadata remains immutable. Repeat the corrected lab with
fresh stores/emulator state, as done here. Unknown legacy origin remains unknown.
The historical notice applies when qualifying historical records are loaded;
ordinary timeline pagination is unchanged.

The existing production-synchronisation gaps remain Campaign 03B requirements,
not repaired or hidden here: durable pending/acknowledged revisions and crash
recovery, conflict selection, finalisation/revisions, deletion/truncation policy,
rich-state transfer, identity/privacy/encryption and deployment hardening. No
background synchronisation, outbox, ledger, deletion propagation or production
cloud resource was introduced.

No owner desktop database was opened, migrated, copied or exported. Only fresh
synthetic directories were used. No physical phone was addressed, no provider
credentials/conversations were accessed, and no release signing properties,
keys or passwords were used. Android builds explicitly unset the permanent
signing-properties variable. All test processes/services were stopped; stores,
AVDs and evidence were retained. At the acceptance handoff, HEAD was still the
reviewed baseline and the changes had not been staged, committed or pushed.

## Authorised direct-main delivery

Following the owner's subsequent instruction to commit and push without creating
a branch, the corrections were separated by responsibility on `main`:

- `95eb073` — historical-context UI, required persisted metadata, migration and rendering regressions.
- `8f8a739` — synthetic local creation, remote-acquisition preservation and isolated native lab verification.
- Acceptance documentation follows in a separate documentation commit.

Before committing, every implementation file matched the SHA-256 recorded in the
verified acceptance manifest. The remote baseline matched local `main`; no merge,
rebase, branch creation or history rewriting was required. Migration 013 remains
unchanged. Only the reviewed source, tests and campaign documentation are included;
APKs, SQLite files and local evidence remain ignored. The acceptance manifest
retains its original pre-commit state as historical evidence.
