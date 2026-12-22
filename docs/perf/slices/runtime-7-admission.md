# Runtime 7 worker admission

Reopened with reviewer approval from d62589e6. Preserve the runtime-7 conversion against runtime-6. Target the team setup ledger, coordinator settlement, member schema projection, managed worker slots and run-engine-session.ts. Keep selected source and slot tied to the setup id. Immediate and deferred workers consume the same launch receipt. Keep JS references local and pass the run slot directly to effects. Check both team sizes against int33d and team-3 against int32y.

## Implementation and verification

This slice supersedes the blocked experiment in runtime-7.md. Rust keeps the source with the member and setup ID until settlement. A ready reply carries the launch slot, source, schema projection and driver actions together. A specialty redirect therefore uses the source actually selected for that reservation. Immediate and deferred starts use the same prepared slot. The worker passes the populated capabilities object directly to the effects host. The schema path still checks the live layout in case options changed after setup.

The first comparison missed the timing limits. The second revision shares completion tickets for internal worker promises, retains the original reaction path for factory results, uses static property keys and merges private layers in one host call. The test for concurrent teams rejects two factories in reverse order and checks error identity.

The final interleaved stock runs passed both blocking comparisons under option B. Native team-3 remained above the aspirational target against int32y. WASM met it. The additional team run against int33d passed on both backends for both sizes. The stock script flags ratios above its own fixed threshold, including passing option B results. History is in the microcase exemption. See int32y.json, int33d.json and team.json in the evidence directory for the paired observations.

The stock crossing probe completed without a cache change. The overrun warnings appear below. The stock runtime proof matched digests but rejected changes to internal binding counts. The separate intervals check compared the complete logs against runtime-6 with explicit deltas for team setup and two model boundaries. Both backends passed that comparison, including retained snapshots and rejected factories. The session, managed and live getter checks also passed. Both stock proof failures and the exact comparison script are included in the evidence.

Formatting, strict workspace and WASM Clippy, Rust boundaries, TypeScript, workspace and CLI builds, generated checks, public API parity, Rust reservation tests, focused backend tests and both full suites passed. The first formatting check overlapped an edit. The final standalone check passed.

## Slice report

~~~text
Base: 1f1677cca6b31594d8cebab6a21f046cf4681ecb   Head: 4d10ad2f3d11ee6b2fa45f31d1a6236f25e16d5c
Handwritten core TS: 8455 → 8200 (-255)   Files deleted: 0   Files added: 0
Debt (secondary): 2782 → 2746 (-36)
Allowlist added: none   Allowlist removed: none
Changed files: 36   Changed tests: 2
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 19428 / WASM 16854 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 4826 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8227 / WASM 7767 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 8287 / WASM 7578 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 21211 / WASM 18594 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1296 / WASM 1245 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
~~~
