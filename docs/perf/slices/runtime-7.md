# Runtime 7

Target member drive, parked waits and worker capability setup in run-team-drive.ts, drive-managed-member.ts, run-worker-setup.ts and run-engine-session.ts. Select the queue entry point when the lease changes. Keep public method descriptors and async host boundaries intact.

## Needs redesign

This is a blocked experiment on runtime-6. No delivery marker. The first native team-3 comparison missed the target after replacing the per-command enqueue callback with a submitter chosen at lease transitions. The second missed after caching team callbacks and batching worker option reads. The implementation reduced named entries but raised low-level traffic and team time. The repeated misses trigger the stop-loss. Leave the accepted runtime-6 base in place.

The stock smoke comparisons used the int32y archive, int33c and runtime-6. The additional team comparison used the same alternating order, warmup and fixture checks with team-12 added. Team-3 failed against int32y on both backends. Against int33c the stock team-3 run passed on native and failed on WASM. Team-12 failed against int33c on both backends. The non-team workloads passed. Raw pairs and the separate team runs are in the blocked evidence directory.

## Profile and proposed change for review

The CPU profile and invocation breakdown point to team construction, spawn, attach and member startup. A worker enters Rust with live objects, reads individual handles, projects the schema and request, and builds a JS options object before returning to the effects host. The cost grows with the number of members. Caching bound functions leaves most of these reads and object writes intact. A faster queue transition alone does not offset startup.

For a new attempt, change the worker admission contract. Keep the policy, schema layout, selected source and member identity in the Rust team engine from admission through launch. Return a single launch receipt with the worker slot and the selected host actions alongside the existing setup settlement. Use the same receipt for immediate and deferred launch. Keep JS references in the existing team-owned slots. The effects host should accept those slots directly instead of rebuilding a second options object through property-by-property calls. Read mutable user getters only at their original callback boundaries. Recompute the receipt when a followup changes generation or the engine redirects a specialty. Measure startup separately from repeated commands with identical model traffic before widening the port. This proposal needs reviewer approval.

## Evidence limitations

The unmodified crossing probe rejected both runs because team-3 WASM imports differed between repetitions. The diagnostic trace isolated the variation to string conversions. Dynamic property names roll over the bounded cache in rust/wasm/src/js_glue/property.rs. The trace shows the same variation on team-12. The report below uses a separate single-sample copy for diagnosis only. It is not a deterministic pass. The repository probe and allowlist are unchanged.

The stock runtime proof matched shared and workload digests but rejected the changed binding intervals. A separate comparison asserted the exact sessionFlow, coreJsGlue and agentPolicy deltas at team setup and the model boundaries on both backends. Callback labels, retained snapshots and rejected factories matched. The session, live getter and managed parity probes passed on both backends. Formatting, both strict Clippy targets, boundaries, TypeScript, generated sources, workspace and CLI builds, public API parity and focused tests passed.

## Diagnostic slice report

```
Base: 1f1677cca6b31594d8cebab6a21f046cf4681ecb   Head: 805d3b52
Handwritten core TS: 8455 → 8202 (-253)   Files deleted: 0   Files added: 0
Debt (secondary): 2782 → 2755 (-27)
Allowlist added: none   Allowlist removed: none
Changed files: 27   Changed tests: 1
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 19428 / WASM 16854 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 4826 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8227 / WASM 7767 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 8401 / WASM 8488 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 21622 / WASM 20107 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1296 / WASM 1245 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

The full forced-native suite passed. The full default suite timed out in the embedding observation privacy property. The complete affected file passed on its single isolated retry with the original timeout. The full default invocation was not green.
