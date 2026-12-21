# MCP catalog refresh

A refresh checks catalog count and byte limits, selects entries, builds definitions in a staging registry, and installs the validated definitions in the live registry. The adapter currently builds the same connection owner and binds its generation and authorization callbacks for every definition. It also serializes and reparses a one-field naming result per tool and re-reads each staged definition through the registry before installation.

The refresh will capture connection capabilities once and reuse the same owner for the whole catalog. Rust will qualify ordinary tool names directly using the same native naming function used by the companion policy path. Names needing lossless JavaScript UTF-16 handling keep the existing codec. A Rust vector retains the validated entries in source order until installation. The live registry can install the completed batch with one registry call. Each tool still needs its own definition and user-call capability. This optimization does not move catalog filtering or live registry storage into a companion handle.

# A2A and journal effects

The A2A single-callback helper currently constructs a full RustTask with a synthetic null payload, a callback map, an opaque result slot, and a second promise job. A2A streaming repeats that route on every iterator read. The direct effect adapter will read the client iterator and await its result under the same dependent abort signal. The Rust reducer stays on the stream handle. Admission checks the original event size. Reduction consumes the detached event after diagnostic delivery, so an observer sees the same frozen event before the next read. The iterator still requests one item at a time, since a limit, cancellation, or diagnostic hook can affect the next read.

The journal filesystem call helper uses the same synthetic task pattern before every positional write, fsync, and close. Its direct effect adapter will call the filesystem capability and await the result in the existing journal job. The Rust journal still owns the append, sync, rollback, and retention policy. Filesystem calls remain ordered to preserve failure and rollback behavior.

# QuickJS host

The QuickJS executor already holds its worker lifecycle and execution limits in Rust. The SDK route currently enters a second generic Rust task whose QuickJS branch only invokes the existing driver. Removing that trip keeps the same worker, guest, timeout, observer, and cleanup behavior. Warm host overhead can improve while worker and module startup remain in the measured public operation. The round-one main-thread profile spent 84% of its time idle while the worker ran.

# Sandbox mode facts

The sandbox already publishes the immutable mode table from Rust at module load. Membership, rank, and the full-access test can use that table directly. This replaces a crossing for each scalar lookup with one transfer at module load. Authorization, escalation, and policy resolution still use their existing Rust state and checks.

## A2A link handoff

The linked client currently builds a request by inspecting JavaScript option and message objects, walks the context map through the host, and settles the send through the generic promise adapter. The integrated baseline was 0.298 ms in TypeScript versus 4.387 ms native and 5.860 ms WASM for `a2a-request/4`. A link handle can own its normalized options, context TTL index, pending context keys, and in-flight request IDs. A start packet carries the input and the sampled wall clock and returns a checked request and an opaque receipt ID. The host dispatches the official client's unary or streaming capability under its cancellation scope. A completion carries that receipt ID and one transport value. Rust checks the budget, projects the public response, and updates the context atomically. A cancelled transport reports only its receipt ID. Expiration removes entries from the ordered TTL index before admission. Observer and integration logger callbacks remain host capabilities. The streaming reducer still needs to expose events in the exact order in which the observer can stop or reject further reads.

## Owned catalog transactions

The catalog handle retains the connection generation, resolved limits, naming policy, filter, and last committed revision. A refresh submits one tool packet for the accepted generation. Rust checks the count and byte limits before applying the allow and deny lists. It validates qualified names in source order and returns one set of staged descriptors. The driver associates the descriptors with the current client capability and installs them together. A matching installation receipt commits the revision. A disconnect or later connection generation invalidates a staged refresh, and a failed installation leaves the last committed revision intact.

A descriptor carries the source position, qualified name, description, timeout, and concurrency permission. The driver associates that position with the original provider tool object. It validates and clones schemas when it constructs the public definition, preserving their JavaScript values. The call retains the admitted client capability and checks that it is current before invoking the original tool name.

## Sandbox policy transport

The 256-entry policy fixture counted 58,592 native and 75,328 WASM trait operations. Each of its 32 calls enters the object bridge, invokes the JSON dispatcher, then passes each equal-depth path comparison across the carrier. The small 4,096-call policy fixture measured 139,264 native and 172,032 WASM operations, so even a policy with no entries pays for bridge dispatch and default handling.

A typed policy entry receives one descriptor with the requested restrictions, trusted defaults, and any already authorized approval. The public driver checks an approval through the same SDK brand and consumption path before capturing other fields. Rust applies authority and normalizes paths, returning the policy with group boundaries for equal-depth entries. The driver applies the host's existing locale collation only within each group and freezes the public policy. This keeps overlapping path precedence and authorization checks in Rust while eliminating one callback for each sort comparison. Cargo paths keep the same authority and sorting rules.

## A2A stream receipts

The linked A2A reader can retain the single outstanding official-client read and send a bounded packet to the Rust reducer. A packet carries the exact pre-detachment UTF-8 width and the detached JSON for each event. The host flushes before requesting another event if the pending record reaches a bound. Rust makes the admission decision in original order and stops reduction at the first rejection. An event that fails admission never reaches the user observer. Successful observations are delivered in read order, and the public result is still materialized at stream completion. The decoder test compares every split in a short fixture and checks event and byte limit precedence.


## Decision callback and promise scope

The 4,096-call prepared callback fixture records 28,672 native and 32,768
WASM trait operations. The default model-list fixture records 8,192 and
12,288. The TypeScript medians were 0.275 ms and 0.388 ms respectively.
Both operations have a host action only. The prepared call invokes the
registered adapter with its captured route and context. The default list
publishes a fresh empty collection. The host can fulfill both operations directly.

Preparation awaits the actual adapter resolver and captures the resulting
model and callback capability once. Invocation forwards the caller's
original request and context, preserving synchronous errors and the
callback's returned promise. A route mismatch goes through the existing
Rust decision error policy. The base model list resolves its collection at
the host. A/B verification should count JavaScript promises and crossings
as well as compare elapsed time and outputs, since the host action itself
also runs in the TypeScript baseline.


## MCP server tool execution

Catalog refresh covers discovery. The calls phase exercises the server.
Each request currently builds a generic task with one execute callback and
then enters the standalone tool pipeline, including that pipeline's
promise and policy adapters. The server can admit its call by tool ID
against the validated registry snapshot and run the same Rust tool state
machine as the agent engine. This operation has one tool slot and stops
after its output receipt. It requests the original parser, authorization
callbacks, and execute and render handlers only as needed.

The MCP host still owns the official server transport and its request
signal. Rust retains the input and output caps, tool deadline, normalized
result, and safe protocol error. The host performs any configured observer
or authorization effect and publishes the final packet once. The calls
profile needs its own before and after comparison because reducing catalog
crossings alone leaves this route in the same end-to-end workload.
