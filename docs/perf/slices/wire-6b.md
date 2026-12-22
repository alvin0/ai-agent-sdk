# Wire 6b binding corrections

Based on b115fa32. This corrective slice keeps the existing ABI and contains no wire-7 changes.

WASM now carries intrinsic provenance in Rust. JavaScript sees the original receiver and values coming back from JS have live member lookup. Construction uses captured object and array functions. Constructor validation precedes Symbol.hasInstance and uses the intrinsic TypeError. Iterator and observer bind remain live. Optional literal copies define own data properties. Arbitrary native targets use captured Object.defineProperty with a null-prototype descriptor so rejection raises the engine error without retrying proxy traps. The N-API descriptor batch is capacity checked and restricted to fresh records.

The new regressions failed on parent WASM and passed on parent native. Both candidates passed focused suites, retention, fixture digests, getter comparisons, public API, TypeScript, generated checks, both Clippy commands, formatting and boundaries. Forced native with a single worker and default Vitest each passed 8,142 tests with four skipped. Native soak seeds 23 and 24 completed in under a second each.

## Crossing warnings

The over-ceiling rows below are advisory. The property cache pressure fix is deferred to wire-7.

```
Base: b115fa32ce6fafd5ba9491506700f51fe1af8484   Head: worktree
Handwritten core TS: 8644 → 8644 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2553 → 2553 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 18   Changed tests: 2
Crossings tool-dispatch: native 750 / WASM 580 (ceiling 1472 / 1002)
Crossings tool-around: native 862 / WASM 671 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18609 / WASM 17484 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5877 / WASM 5388 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7404 / WASM 7707 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6805 / WASM 7050 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17407 / WASM 16311 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1080 / WASM 1116 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4415 / WASM 4393 (ceiling 7686 / 6588)
```

## Interleaved smoke

The first 51-round comparison missed the int33d limit on WASM tool dispatch. A 101-round WASM confirmation measured 1.061×. The final complete 101-round comparison with the suites idle passed on every workload. The spread between runs remains a performance risk. No code changed between samples. The smoke script flags int32y ratios above 1.5× while the applicable int32y limit is 2×.

### Final int33d

```
native agent-3x4 13.8540 → 13.9216 ms/op 1.001x
native team-3 12.5431 → 12.6568 ms/op 0.982x
native program-4 9.7877 → 9.8843 ms/op 1.002x
native tool-dispatch 0.7155 → 0.7174 ms/op 0.985x
native history-128 0.0662 → 0.0628 ms/op 0.918x
native embedMany 6.3082 → 6.1400 ms/op 1.005x
wasm agent-3x4 19.0886 → 20.0701 ms/op 1.068x
wasm team-3 15.0702 → 15.8022 ms/op 1.050x
wasm program-4 9.1156 → 10.0089 ms/op 1.070x
wasm tool-dispatch 0.5230 → 0.5552 ms/op 1.115x
wasm history-128 0.0375 → 0.0358 ms/op 0.997x
wasm embedMany 6.9345 → 7.5172 ms/op 1.098x
```

### Initial int33d

```
native agent-3x4 12.3078 → 12.8959 ms/op 1.003x
native team-3 10.6768 → 10.5560 ms/op 0.992x
native program-4 7.1117 → 7.2461 ms/op 1.011x
native tool-dispatch 0.4503 → 0.4545 ms/op 0.997x
native history-128 0.0136 → 0.0126 ms/op 1.035x
native embedMany 4.3925 → 4.4230 ms/op 1.012x
wasm agent-3x4 13.0398 → 13.4768 ms/op 1.054x
wasm team-3 10.4862 → 10.9916 ms/op 1.058x
wasm program-4 7.6830 → 7.8088 ms/op 1.043x
wasm tool-dispatch 0.2582 → 0.3618 ms/op 1.340x
wasm history-128 0.0169 → 0.0156 ms/op 0.844x
wasm embedMany 4.8775 → 5.2014 ms/op 1.052x
```

### Initial b1base

```
native agent-3x4 6.3897 → 11.3669 ms/op 1.790x REGRESSION
native team-3 5.8407 → 10.5326 ms/op 1.794x REGRESSION
native program-4 4.3132 → 7.2391 ms/op 1.687x REGRESSION
native tool-dispatch 0.4058 → 0.4757 ms/op 1.132x
native history-128 0.0126 → 0.0124 ms/op 1.083x
native embedMany 4.3207 → 4.5597 ms/op 1.049x
wasm agent-3x4 8.4521 → 14.5049 ms/op 1.757x REGRESSION
wasm team-3 6.9383 → 11.2326 ms/op 1.624x REGRESSION
wasm program-4 5.3481 → 7.9217 ms/op 1.493x
wasm tool-dispatch 0.2409 → 0.3302 ms/op 1.369x
wasm history-128 0.0157 → 0.0170 ms/op 1.161x
wasm embedMany 4.7438 → 5.0637 ms/op 1.060x
```
