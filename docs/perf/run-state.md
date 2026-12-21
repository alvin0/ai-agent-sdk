# Run state ownership

## Ledger, observation, and history

The SDK run kept operation admission, operation status, terminal state, and history metadata behind JavaScript objects even when the values originated in Rust. The run now keeps the ledger lifecycle and operation index in Rust. The history host keeps its journal metadata in a Rust cell and uses the portable transaction policy directly.

Observation snapshots and correlations use the portable observation policy in the Rust call that reads their source. The observation sequence stays in Rust. A default no-op span observer advances the sequence without allocating an event. Installed observers still receive events in their original order.

The hot path should have zero entries to the SDK's ledger lifecycle methods, history journal metadata methods, and observation policy dispatcher. The separate public compatibility bindings retain their existing transport.

## Session, team, and executor

The session starts a typed Rust run driver. The Cargo adapter feeds the same driver through the host-effect protocol. The SDK adapter calls Rust methods for internal work and awaits JavaScript only when the host operation returns a pending value. The driver uses separate actions and checks, with typed run facts, lifecycle finalization, and image/document modality inputs. It keeps the terminal lease, trace operation table, and event buffer in Rust. A public event is materialized once and passed through to the async iterator or user observer.

An owned task polls its bridge once per completion wave and dispatches the returned Rust effect enum. The callback payload, HTTP request, or event becomes a JavaScript argument at the host invocation. Older or JavaScript-backed task fixtures keep their wire adapter.

The agent definition port holds input references, iterator state, and opaque value indexes for the lifetime of one call. Limits use the same Rust reader as Cargo. Validation runs in one call even when it reads values lazily to preserve the order of observable JavaScript getters.

The local team roster stores typed member metadata and reservations in Rust. JavaScript supplies the session and transport objects, and retains those opaque references in the JS object graph. Wake watermarks live in the member's Rust state. The handle stored with the member keeps that data alive without keeping the member or session rooted from Rust. A compatibility fixture may still supply the old wake carrier.

The agent and turn iterators use a capacity-one Rust handoff. A JavaScript promise acknowledges the host effect when a producer must wait for consumer demand. The internal read observes the Rust state directly. Closing a run wakes producers and consumers and retains the existing cancellation and teardown behavior.

The trace should have zero SDK entries for TeamRosterState.apply on local roster operations, TeamWakeState on SDK-owned members, and LoopEventQueue.step during agent or turn iteration. Compare the complete counts and wall time with the previous slice, with a budget of 6,000 tracked Js operations and 1,500 binding entries for agent-3x4 on each backend. Track team-3 against the same thresholds.
