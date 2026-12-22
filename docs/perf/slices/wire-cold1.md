# Wire cold path — stream failures

## Selection before implementation

Reviewed the largest candidates first. The model cursor is a per-pull loop. In `run-engine-model.ts` the setup work supplies live model getters and capability handles to the existing Rust owner. `run-catalog-capabilities.ts` includes per-turn capture and per-call registry replacement. `run-model-io.ts` is per-dispatch iterator plumbing. The request configuration functions in `run-model-input.ts` and admission in `run-lifecycle-admission.ts` already forward to Rust. `run-model-stages.ts` is generated.

Selected `run-stream-errors.ts` for removal and the error-only sites of `run-engine-stream.ts` for integration. Preserve the delayed async-generator throw on duplicate consumption, the identity of rejected values, abort code extraction, and the shared seal reason. Leave stream reads, publication, turn drive, session and managed drivers, and tool dispatch unchanged. Keep the binding-independent bootstrap in `model-error.ts`.

## Implementation and initial checks

Rust now selects the report or propagates the exact thrown value. It creates stop, seal and abort errors only on those paths, reading the live Error constructor and Object.assign. The host retains the asynchronous generator boundary for duplicate consumers. The new tests passed on the unmodified base and both rebuilt carriers, including primitive rejections and shared seal identity. Cold failures now enter the binding. The measured workload JSON is byte-identical to int33c, including named entries. Historical int32y ceilings remain exceeded on the same workloads as int33c.

The first interleaved comparison exceeded the cold threshold on native history. No history code changed. Retain the original measurements and repeat the same comparison once to check for timing noise.

## Acceptance

**Blocked — Needs redesign.** The longer timing-only repeat still exceeds the cold gate on native history. The WASM history ratio on repeat is below the threshold before rounding. The other workloads stayed within the limit on both comparisons. The history workload calls projectHistorySurface on an existing array. It does not invoke stream error handling. The measurements do not isolate a cause. No history or benchmark code was changed.

The comparison used the same fast build settings and an archive rebuilt directly from the integration base. Each invocation used `node scripts/perf/p1-smoke.mjs --prior /tmp/w75/cold1parent` with separate recording files. The initial and repeat samples use the round counts shown below. Ratios are medians of paired measurements.


```text
P1_AGENT_ROUNDS=101
native agent-3x4 16.3195 → 16.4322 ms/op 1.005x
native team-3 13.1553 → 12.7397 ms/op 0.951x
native program-4 8.7241 → 8.6527 ms/op 1.011x
native tool-dispatch 0.5980 → 0.6018 ms/op 0.987x
native history-128 0.0173 → 0.0195 ms/op 1.087x
native embedMany 5.6973 → 5.9474 ms/op 1.036x
wasm agent-3x4 18.7740 → 18.3214 ms/op 0.977x
wasm team-3 11.9839 → 12.2968 ms/op 1.021x
wasm program-4 8.9062 → 9.2876 ms/op 1.011x
wasm tool-dispatch 0.5042 → 0.5029 ms/op 1.013x
wasm history-128 0.0206 → 0.0227 ms/op 1.094x
wasm embedMany 5.9109 → 6.1917 ms/op 1.021x
```

```text
P1_AGENT_ROUNDS=201
native agent-3x4 14.8752 → 15.0207 ms/op 0.999x
native team-3 12.4969 → 12.7574 ms/op 1.012x
native program-4 9.5477 → 9.6671 ms/op 1.012x
native tool-dispatch 0.7395 → 0.7559 ms/op 1.011x
native history-128 0.0311 → 0.0388 ms/op 1.206x
native embedMany 6.8279 → 6.9099 ms/op 1.010x
wasm agent-3x4 13.0888 → 13.0783 ms/op 1.015x
wasm team-3 16.2473 → 16.3273 ms/op 1.005x
wasm program-4 10.8935 → 11.0182 ms/op 1.004x
wasm tool-dispatch 0.6351 → 0.6479 ms/op 0.999x
wasm history-128 0.0237 → 0.0250 ms/op 1.050x
wasm embedMany 6.8682 → 7.0165 ms/op 1.017x
```

## Verification

Both strict Clippy checks, formatting, boundaries, generated facades, TypeScript, API parity, retention checks, packed fixtures and both full suites passed. The focused WASM embedding observation test timed out in the combined run and passed in isolation at its original timeout. The parent and candidate getter logs and output evidence were byte-identical for each carrier. The measured counts file matches [int33c](int33c-counts.json) byte for byte.

## Slice report

```text
Base: efad681ca8fc2356f91ba3c112ab38911b83eb1f   Head: worktree
Handwritten core TS: 8929 → 8912 (-17)   Files deleted: 1   Files added: 0
Debt (secondary): 2789 → 2767 (-22)
Allowlist added: none   Allowlist removed: none
Changed files: 7   Changed tests: 1
Deleted: internal/rust-host/run-stream-errors.ts
Crossings tool-dispatch: native 751 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18635 / WASM 15993 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5852 / WASM 4834 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7346 / WASM 6870 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6785 / WASM 6277 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17261 / WASM 14764 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 999 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```
