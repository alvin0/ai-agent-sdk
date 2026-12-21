# Journal batch execution

The journal stress fixture exports four batches of 256 events and compares the receipts and every recovered event and original JSON payload. Each batch currently converts JavaScript event objects through a cursor, allocates one internal promise per record, scans retained files, and performs each append through the generic host-task driver. The full instrumented fixture, including setup and recovery, counted 26,697 binding entries and 430,293 tracked operations on native, and 29,782 entries and 490,189 operations on WASM. The promise adapter, companion policy, and executor account for 278,822 native and 293,220 WASM operations. The timing interval covers exports only. Median elapsed export time was 72.833 ms in TypeScript, 504.954 ms on native, and 490.614 ms on WASM. See [progress.md](progress.md) for spreads and the small fixture.

## Owned state and commands

The Rust journal holds the event index, batch receipts, segment positions, acknowledged cursor, retained inventory, and outstanding append. The host retains file handles, caller-facing promises, and the clock and segment-name capabilities. Export accepts one serialized batch in insertion order. Rust validates, frames and hashes the original JSON exactly once. A repeated batch ID returns its existing receipt or the same changed-batch error. Public stage uses the same admission and append path with a single record.

A step may request a directory inventory, an exclusive open, a positioned append, a truncation, a sync, a close, or an atomic cursor update. Host completions carry the receipt and actual persisted length. The dispatcher executes only the requested filesystem calls. A successful run of consecutive records in one operational segment uses one append effect and one completion. A segment, capacity, or required durability boundary ends that run. The cursor and recovery commands keep their existing serialized ordering with exports.

## Recovery and failure ordering

The planner retains line boundaries until the host reports its committed prefix. A failed append can retain complete confirmed records and must remove an incomplete tail before any subsequent write. A rollback failure closes admission for the journal and preserves the original failure shape. A sync failure retains the original event identity so the caller can retry without duplicating the data. Release of acknowledged records updates storage and receipt state before the next capacity decision.

The driver samples the provided clock in record order and supplies dates with the operation that consumes them. An expired timestamp or rotation consumes only the facts needed to decide that record. Audit and reliable modes preserve their existing sync boundaries. An export caller's abort stops waiting for its receipt while writes that have already been admitted continue. Recovery must return the same payloads, checksums, truncation and quarantine results.
