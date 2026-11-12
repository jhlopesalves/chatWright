# Campaign 03A: conversation identity, ordering and provenance

Follow-up: [Campaign 03A.1](CAMPAIGN_03A_1.md) records the final historical-context
and synthetic local-provenance corrections and the repeated native two-device evidence.

Baseline: `af89d74c1db4b1b27e1858b63b938f28a07afbd8`. Campaign 03A was implemented
and verified using synthetic data. Owner databases, physical phones and
release-signing credentials were not used.

## Decision and invariants

Schema 13 adds four fields to `messages`:

| Field            | Meaning                                                                            |
| ---------------- | ---------------------------------------------------------------------------------- |
| `position`       | Immutable zero-based position within a conversation; unique with `conversation_id` |
| `predecessor_id` | Previous persisted message identity, null only at the root                         |
| `provenance`     | Acquisition here: `local`, `branch_copy`, `imported`, `legacy_unknown`             |
| `usage_local`    | This installation owns the record's usage accounting                               |

Message IDs remain the existing globally unique identities. Positions determine
presentation, replay loading and pagination; timestamps remain unchanged display
and calendar-accounting data. Equal timestamps, different offsets/precision and
backwards clocks do not affect new ordering. No SQLite rowid enters a payload or
an operational history-order query.

The predecessor describes the preceding **recorded history**, including failed
attempts. It does not claim that a failed attempt was sent to a provider. Existing
provider replay/filtering and continuation state retain that responsibility.
Request preparation captures the persisted head; acceptance checks it inside the
user/placeholder transaction. A changed head rejects both send and retry before
new rows or provider execution. Existing generation reservations continue to
exclude overlapping local generations.

The chain is deliberately linear. An integer position alone cannot reconcile
independent device writes. Portable validation checks contiguous positions,
unique identities and the exact predecessor at every position; reconciliation
then requires equality of the entire common prefix, including content and route.
Only an identical snapshot or a strict prefix extension can be combined. This
also detects changed earlier state under a shared head. It does not authenticate
a sender's claim to have observed that history.

Rejected alternatives: timestamp/UUID sorting invents dialogue order; local
rowids are not portable; predecessor-only topological sorting still needs a policy
for sibling continuations. A DAG, CRDT or event-sourcing framework would add
conflict policy beyond this campaign. No automatic conflict branch, interleaving
or last-write-wins rule is implemented.

## Migration and lifecycle

`013_message_identity.sql` runs transactionally with foreign keys enabled. It
adds columns without rebuilding `messages`, materialises each old
`(created_at,rowid)` order once, and backfills positions and predecessors. An
indexed temporary mapping avoids repeated unindexed scans. Existing IDs, text,
timestamps, branch references, accounting columns, attachments, web records,
tool runs, surfaces and FTS documents are preserved.
This follows SQLite's [ADD COLUMN](https://www.sqlite.org/lang_altertable.html#alter_table_add_column)
and [trigger](https://www.sqlite.org/lang_createtrigger.html) contracts.

Legacy predecessors record observed order, not reconstructed causal evidence.
Legacy rows become `legacy_unknown`, except `history_copy=1` in an identifiable
branch, which supplies evidence of branch acquisition. Every legacy row retains
its old accounting eligibility through `usage_local = 1-history_copy`. No
timestamp, content or billing value is repaired or guessed.

SQLite insertion triggers assign the next position and predecessor in the same
statement as every ordinary insert. `-1` is an insertion-only sentinel, replaced
before the statement returns; unsaved request drafts also use it. Explicit
portable positions must extend the current head. A unique index, a deferred
predecessor foreign key and immutable-metadata trigger protect the chain. The
deferred reference permits whole-conversation cascade deletion without losing
the predecessor constraint. Normal code has no individual-message deletion path.

The rule covers first-turn creation, user insertion, accepted turns, assistant
placeholders, retries, branch copying and edited branches. Completion, failure
and cancellation retain their placeholder's ordering/acquisition metadata.
Branch copies still receive new identities and share existing attachment
entities; their predecessors reference the new branch's copies. Edited turns
append using their actual creation time, without timestamp clamping.

Accounting now filters `usage_local`, independently of provenance and the
compatibility `history_copy` bit. New branch copies set `branch_copy`,
`history_copy=1`, `usage_local=0`. Imports set `imported`, `history_copy=0`,
`usage_local=0`; ordinary local rows default to `local`, `usage_local=1`.
Import never overwrites an existing row's acquisition or accounting values.
Ordinary timeline rendering has no new label. Request details explain imported
or copied acquisition, and only explicit branch provenance/ancestry produces a
branch indicator. Ambiguous non-accounted legacy history receives a neutral
origin-unconfirmed explanation.

The ordering audit covered `messages::{load_selection,message_page,generation_history}`,
`portable::read`, `conversations::branch_prefix` and every message INSERT. The
lab's timestamp sort and edited-branch timestamp clamp were removed. Remaining
timestamp uses are creation/display metadata, conversation activity, usage
calendar bounds, web/tool/surface timestamps and frontend date separators or
request details. `MessageTimeline` iterates the returned array without sorting
by date; session pagination concatenates ordered windows. FTS still uses its
own document rowids, which are unrelated to message identity/order. Attachment,
citation and tool `position`/`sequence` fields retain their separate meanings.

## Portable v2 and compatibility boundary

The bounded text-only contract now requires `version: 2`, `position` and an
explicit nullable `predecessorId` on each message. Nullable route fields must
also be present. Unknown/duplicate fields, duplicate IDs, invalid routes,
unresolved predecessors, gaps, reordered arrays, invalid timestamps, partial or
empty text, over 256 messages, over 64 KiB per message and over 256 KiB per
snapshot reject the entire object. RFC 3339 timestamps are accepted verbatim
with ordinary application offsets and fractional precision; they are not
required to be monotonic or bounded by the conversation clock.

The existing narrow exclusions remain: attachments, assistant/folder/branch
dependencies, non-default conversation settings, web/tool/surface records,
provider continuation state, errors and accounting cannot be transferred. No
settings, keys, device paths, provider billing values or executable state have
payload fields. Legacy/branch acquisition is also rejected at export because
observed historical order alone does not establish a portable causal baseline.
This is a foundation for synchronisation, not general production-history export.
In particular, a normally generated response with provider state/accounting
remains unsupported by this text-only lab contract; its genuine local accounting
is retained if an exchange is rejected.

V1 is explicitly rejected. Its timestamp union cannot establish whether a
history was causally linear, so there is no automatic v1-to-v2 converter. The
original experiment and evidence remain inspectable at the baseline commit.
The retained development lab now uses v2 payloads/envelopes and a separate marked
`synthetic-sync-v2` directory, leaving v1 stores intact. Start with fresh synthetic
v2 fixtures and emulator state to repeat it. Promoting legacy/v1 history requires
an explicit baseline-review policy in later work; changing a JSON version number
or renumbering a union is not a migration path.

Imports validate before mutation, compare local history under their transaction,
insert only a compatible missing suffix, run ordinary FTS triggers and check
foreign keys before commit. Same-ID divergence or a global identity collision
rolls back; exact repeats perform no writes. Existing IPC commands and cursor
identities remain unchanged. Transport-independent types have no Firebase types.

## Conflict report

| Ubuntu / Android histories                                                   | Result                                                                                                |
| ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| Both hold `C`; Ubuntu adds `U1,A1`; Android still holds `C`                  | Compatible prefix extension; Android can receive `U1,A1`                                              |
| Android receives that extension, then adds `U2,A2`                           | Compatible extension of the same chain                                                                |
| Both independently add `U1,A1` and `U2,A2` after `C`                         | Rejected at the first different position/predecessor continuation; both local dialogues remain intact |
| Both independently add assistant responses after the same user turn          | Rejected even if clocks differ or response text happens to match; identities differ                   |
| Shared identity has changed text, route or predecessor                       | Rejected; no overwrite                                                                                |
| Missing predecessor, cycle, non-root start or gap                            | Rejected before mutation                                                                              |
| Import encounters local partial/failed or unsupported rich/accounted history | Rejected without dropping those records                                                               |

Campaign 02B previously unioned the independent device continuations. V2
deliberately rejects that case. There is no automatic recovery policy: retrying
the conflict remains a conflict; a later compatible operation still succeeds.
Title/route edits are still explicit conflicts. Deletion propagation and
distinguishing a truncated snapshot from a stale prefix remain deferred.

## Verification evidence

Evidence is saved under `test-results/campaign-03a/` (ignored local artefacts).
The source tests use only disposable synthetic databases.

| Executed check                                                                                                         | Result                                                                                                                                               | Evidence                                                                                                                    |
| ---------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Baseline `pnpm verify`                                                                                                 | 12 Node, 430 Vitest, 176 Rust tests passed                                                                                                           | [baseline](test-results/campaign-03a/baseline-verify.log)                                                                   |
| Final `pnpm verify`                                                                                                    | 12 Node, 433 Vitest, 185 Rust tests passed; Svelte/TypeScript zero errors/warnings; formatting, normal Clippy, frontend build and Cargo check passed | [verification](test-results/campaign-03a/verify.log)                                                                        |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib db::`                                                  | 53 persistence tests passed                                                                                                                          | [persistence](test-results/campaign-03a/persistence-tests.log)                                                              |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml --features experimental-sync --lib`                          | 187 passed; one emulator-only test ignored in this invocation                                                                                        | [feature tests](test-results/campaign-03a/feature-tests.log)                                                                |
| Same command filtered to `real_emulators -- --ignored --nocapture`                                                     | The ignored test executed separately and passed against real Auth/Firestore emulators                                                                | [emulator test](test-results/campaign-03a/emulator-test.log)                                                                |
| `cargo clippy --locked --all-targets --features experimental-sync --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed, including lab binary/test compilation                                                                                                        | [feature Clippy](test-results/campaign-03a/feature-clippy.log)                                                              |
| `pnpm build:desktop`                                                                                                   | Normal optimised Linux desktop executable built                                                                                                      | [desktop build](test-results/campaign-03a/desktop-build.log)                                                                |
| Normal Android debug APK build, ARM64 and x86-64, locked dependencies                                                  | Both APKs built; signing-properties variable unset                                                                                                   | [Android build](test-results/campaign-03a/android-build.log)                                                                |
| `cargo check --locked --release --features experimental-sync --manifest-path src-tauri/Cargo.toml`                     | Expected failure at the explicit development-only compile guard                                                                                      | [release guard](test-results/campaign-03a/release-feature-guard.log)                                                        |
| `/usr/bin/python3 tests/message-identity-native-qa.py`                                                                 | Two actual normal-release GTK launches: schema 12 to 13, tied-timestamp history rendered in preserved order, no branch label; reopen successful      | [native result](test-results/campaign-03a/native/results.json), [screenshot](test-results/campaign-03a/native/launch-1.png) |

The schema-12 fixture contains 159 messages across a source and branch,
attachments/extractions, accounted web/model usage, tool runs and Study/Visual
records. Tests compare every original message column and all dependent tables,
then traverse 37-message pages against the pre-migration order. Reopening makes
zero writes; `PRAGMA integrity_check` returns `ok`, foreign-key violations are
zero, predecessor/position violations are zero and FTS integrity passes. The
original 12 input / 8 output tokens and USD 0.125 accounted cost are unchanged.
Frozen schemas 8, 10 and 11 also pass extended compatibility tests. Failure
injected during backfill rolls back added columns, version and temporary state;
retry succeeds. Import failure after an earlier INSERT rolls back conversation,
message and search records. The existing 1,000-message hydration/replay test
retains nine UI SELECTs and four generation SELECTs.

The emulator test verifies compatible retrieval, independent-head rejection,
same-ID divergence, repeated conflict retry, local import rollback/retry, stale
remote revisions and anonymous/cross-user/outside-path/list/delete rejection.
This uses synthetic accounts under `demo-chatwright-sync`, following the
[local emulator workflow](https://firebase.google.com/docs/emulator-suite/install_and_configure).

The native harness initially encountered the editor's stale accessibility bus
and inherited Snap library paths; it now starts a clean private D-Bus session
and closes the initial no-key settings dialog before inspecting the timeline.
Test-fixture construction and formatting/Clippy errors were corrected before
the passing runs above. Android's build reports existing Gradle deprecation
warnings; it reports no Rust/Clippy/type failure.

Not executed: physical Android runtime, installation/update of any owner's APK,
signed Android release packaging, paid/live provider requests, and the complete
two-device native Campaign 02B trace. Updated native/Android lab drivers are
retained for later use; this campaign's conflict exchange ran on real host
Firebase emulators and independent SQLite files. No Android device was attached.

APK/binary hashes and a complete changed-file inventory are in the local
[manifest](test-results/campaign-03a/manifest.json). The implementation and campaign
report are delivered in separate commits directly on `main`, following review.

## Modified surfaces

- Persistence: `db/connection.rs`, `messages.rs`, `conversations.rs`, `usage.rs`,
  `portable.rs`, and migration `013_message_identity.sql`.
- Generation: `commands/chat.rs` passes the prepared head to atomic acceptance.
- UI: `lib/types.ts`, `ChatMessage.svelte`, `App.svelte`; corresponding branch
  fixtures and provenance rendering tests.
- Compatibility/regressions: frozen `schema-v12.sql`,
  `message_identity_migration.rs`, existing older-migration/schema expectations,
  portable/turn/hydration tests and `message-identity-native-qa.py`.
- Lab: `sync_experiment/{mod,transport,tests}.rs`, Firestore envelope rules,
  developer controls, native/Android QA drivers and the experiment document.

## Campaign 03B handoff

The minimum ledger needs a transactionally recorded pending snapshot/head or
operation whenever local conversation state changes, plus an acknowledged
remote revision and prefix/head for each conversation and transport/account.
Retries need durable attempt/acknowledgement state, bounded backoff and a record
of remote success followed by local failure. Publication must remain conditional
on the fetched opaque revision, and local acknowledgement must only clear the
specific published version so a newer local continuation remains pending.
The ledger must be installed before ordinary history is synchronised; an
in-memory queue cannot close the crash window.

Still to decide: how users retain/select competing histories; approved legacy
baselines; message revisions/finalisation and richer provider-state transfer;
metadata edits; truncation versus deletion and tombstones; branch/dependency
transfer; account/device identity, privacy and encryption. Predecessors and
positions do not solve those questions. No outbox, revision ledger,
authentication UI, production cloud resource, background worker, attachment
transfer, Drive integration or encryption system was added. Normal builds still
omit the experimental transport; release builds with its feature must fail.
