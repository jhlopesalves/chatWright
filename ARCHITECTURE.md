# Architecture and persistence invariants

## Logical sends and deletion

`generation::Reservation` owns a conversation from preparation through final
response persistence. The global coordination mutex protects only reservations,
phase transitions, cancellation channels and deletion markers. Database reads,
attachment integrity checks, context calculation and provider request construction
run outside it, on a blocking worker. Duplicate sends, retries and branching cannot
pass an existing reservation for the same conversation.

An unsaved workspace has a frontend-generated `pending:<uuid>` identity. Send
passes it as `start_chat.preparation_id`; the backend validates and reserves that
same identity before queueing preparation. It is never a SQLite conversation key.
The first-conversation transaction allocates an independent persisted ID, and
promotion from the pending workspace to that ID is explicit. Existing sends also
reserve their conversation before queueing preparation.

Before each native start/send dispatch the frontend awaits a one-use operation
permit, then rechecks its logical send's cancellation flag. Tauri schedules async
commands independently, so invocation order alone cannot guarantee that reservation
precedes Stop. Stop invalidates that exact permit under the reservation mutex, or
signals the reservation that already claimed it. A delayed command with a missing,
used or expired permit returns `Cancelled` before preparation or provider execution.
Old Stop commands cannot affect a new permit in the same conversation. Pending
start and promoted send use separate permits within the same frontend lifecycle;
conversation identities still own persistence, deletion barriers and event routing.

Claim consumes a permit atomically with reservation installation. Frontend dispatch
cleanup releases unclaimed permits on every exit. Unused permits are capped at 128
and expire after five minutes as a fail-closed fallback for an abandoned renderer;
expired entries are reclaimed on the next permit allocation. Cancellation stores no
tombstones. The frontend retains its operation until both the send acknowledgement
and stream reconciliation finish, or deletion explicitly suppresses reconciliation.
Terminal phase history is bounded, and settled patch queues release their entries.

Preparation validates the complete request before inserting a new user message or
assistant placeholder. An error drops the reservation. A successful preparation
transitions from Preparing to Active under a short lock; the async provider worker
then owns the guard until final persistence. Stop is available during attachment
preparation, backend preflight and generation. Ingestion cancellation is local and
checked after each bounded upload and before dispatch. Backend Stop addresses the
pending preparation ID or the persisted conversation ID as appropriate. Cancellation
is checked after history loading, before activation, after acquiring the acceptance
transaction lock and before commit; the orchestrator and adapters check again before
provider execution. Cancelled preparation leaves no accepted turn or new conversation.
Blocking operations finish at their bounded boundary rather than being forcibly
interrupted. Guard destruction releases reservations and notifies waiters on errors,
cancellation and unwinding. Cancelled preparation preserves the draft and returns to
idle after cleanup; ordinary cancellation is not an application error. Generation
cancellation retains its saved turn, partial response and accountable usage.

Pending discard marks the workspace before cancelling and awaiting its logical send,
including staging cleanup and any outstanding start acknowledgement. A cancelled or
discarded start cannot promote or continue into provider execution. If first-message
acceptance won the cancellation race, its saved conversation is deleted before discard
can complete. Cleanup failure is reported rather than silently acknowledging discard.
The session independently rejects stale promotion, and a discard confirmation that
arrives after promotion resolves to the persisted conversation. Deleted-conversation
acknowledgements and stream events cannot restore the removed workspace.

Conversation deletion marks the identity, cancels any reservation, waits without
holding the mutex, then deletes. Assistant deletion marks the assistant identity
and waits for associated reservations, including unsaved starts with no SQLite
conversation yet. Both assistant-deletion choices cancel associated work before
removing the assistant; preserving chats then detaches them as ordinary chats.
Deletion markers use guards and reference counts so overlapping or abandoned
commands do not strand an identity. No SQLite or filesystem work runs under the
coordination mutex, including branch copying and assistant-chat enumeration.

Accepted turns in existing conversations are one SQLite transaction: user message,
attachment links and staged flags, request modes/Study-response state, first-message
title where appropriate, and assistant partial placeholder either all commit or all
roll back. The authoritative rows are returned from that transaction. Retry inserts
only a new assistant placeholder against the saved user turn. Provider execution
begins after commit and is never part of the acceptance transaction. First-chat
creation likewise commits its conversation, first user message and metadata together.

Conversation patches validate supplied values and update only supplied columns;
they never write unrelated fields from a stale whole-row snapshot. Omitted folder
assignment is preserved, while explicit null removes it. `quick_chat_route` is
best-effort convenience state after an ordinary chat creation or patch. Failure to
remember it cannot change the acknowledgement of an authoritative conversation
mutation that has already committed.

The session serialises patch dispatch and acknowledgement per conversation. Each
patch applies its optimistic state when it reaches the queue head, then reconciles
or rolls back before the next patch captures its baseline. Other conversations have
independent queues. Deleted or disposed sessions reject queued dispatch and ignore
late acknowledgements; patch completion never changes selection or history. Send
waits for prior patches to settle before preparing its route, so a queued model
change cannot execute after generation has begun.
Patch acknowledgements reconcile their supplied fields only, preserving unrelated
conversation fields already updated by stream completion while the IPC result was
in transit.

The current conversation's provider/model picker is unavailable throughout attachment
preparation, sending, generation and finalisation, including its keyboard entry point.
Route patch dispatch rechecks that conversation's phase after any asynchronous consent
or history lookup. Other conversations remain independently editable, and the picker
becomes available again after completion or cancellation. Harmless conversation actions
retain their existing availability.

## History and provider boundaries

Generation intentionally replays complete eligible history. It does not summarise,
truncate or apply a hidden context window. `db::generation_history` shares the
ordered hydration path but uses four queries: messages, attachment references,
request modes and validated native surfaces. It retains role/content/status,
provider/model provenance, provider continuation state and Study-response flags.
Office extraction references are resolved in the bounded preparation queries.

The ordinary nine-query UI path additionally loads Web metadata, sources,
citations, Web activity and tool runs. Neither adapter uses those five relations
as historical provider input: sourced answer text and provider continuation state
remain in the four-query path. UI token/cost fields and pricing snapshots are
also omitted from generation reads. Regression tests compare both adapters'
request bodies and retain the 1,000-message/120-mounted-message check, including
old text, images, PDFs and encrypted reasoning.

Provider catalogue acquisition and capability mapping live in each provider's
`models` module. Request builders, stream parsing and continuation/replay contracts
retain their existing implementations. Attachment replay/context validation lives
in `attachments::provider_input`, separate from immutable storage and ingestion;
Office parsing remains in `extraction`.

A provider change in a saved non-empty conversation requires frontend consent
before persistence. The prompt names both providers and explains that relevant
prior messages and attachments may be sent on subsequent requests. Emptiness is
checked from persisted history rather than the current mounted page. Same-provider
model changes and empty/unsent conversations require no prompt. This changes the
human privacy boundary, not cross-provider replay semantics.

Logical-turn accounting sums per-request usage and costs. Identical reported
service tiers stay identical; known disagreement is `mixed`. Missing tier metadata
keeps the aggregate unknown unless known requests already prove disagreement.
Token and cost evidence remains available independently of tier uncertainty.

## Local work and Settings

Attachment finalisation, image loading and preview preparation use Tauri's blocking
workers. Store clones share upload coordination. Original storage, SHA-256 checks,
complete-or-fail extraction, archive/workbook limits and staged cleanup semantics
are unchanged. Hashing and extraction-metadata serialisation finish before the
SQLite ingestion transaction; the lock covers persistence, not parsing.

One Settings Save validates the budget and Web values before mutation, then writes
instructions, budget, supplied keys and Web preferences in one SQLite transaction.
An omitted key is preserved; an explicitly empty key clears it. A regression
trigger rejects the last write and proves every preceding preference/key change
rolls back. Keys remain plaintext in SQLite; OS credential storage is unresolved.

## Generated Artifacts

Opening or switching an Artifact is inert. Run executes current editor contents
in a new Blob iframe. Reset restores assistant source and releases the current
preview, requiring another Run. Rerun, switch and close revoke old Blob URLs and
clear the old run identity/console state. Application action-dialog state has a
single owner; replacement and disposal cancel pending answers instead of leaving
an unresolved operation.

The opaque iframe keeps `sandbox="allow-scripts"`, restrictive CSP, no network,
no parent/Tauri authority and bounded console reporting. This is authority
isolation, not hard CPU/memory resource isolation. Browser tests exercise the Run
boundary alongside the existing CSP, interaction, animation and containment probes.

## Migration compatibility

Historical migration SQL is unchanged. Frozen schema fixtures 8, 10 and 11 migrate
to version 12 and reopen idempotently. The schema-8 fixture explicitly preserves
the historically missing attachment update trigger rather than deriving its shape
from today's migrations during the test. Existing tests also cover older versions,
missing-trigger combinations and migration failure rollback.

Compatibility checks cover foreign keys, search triggers/indexes, attachment
references, tool-run provenance, request modes, native surfaces and explainers.
Migration 012 copies existing `payload_json` text verbatim, including whitespace
and Unicode; tests compare raw persisted rows before and after migration.
