# Wire conversion under option B

Selected run-engine-compaction.ts and run-engine-stream.ts before implementation. Move summary routing, lifecycle, model disposal, manual accounting and event queue ownership to Rust. Preserve the host await points and iterator protocol. The request, receipt and port declaration modules are generated and do not count toward handwritten removal. Include cold1 from the same int33c base. The original cold timing result is historical under the new microcase rule.

The Rust compaction driver now coordinates manual and model summaries, accounting, disposal and delivery. The stream driver owns queue and settlement transitions. TypeScript retains host callbacks and asynchronous iterator waits.

Native records use property definitions for every field count. WASM defines own writable, enumerable, configurable data properties and falls back to the ordinary function instance check when the constructor has no instance method. The WASM initializer captures the JSON pair for private packets. Public JSON operations still perform live member reads.

The managed worker dependency and nested tool result probes reproduced live JSON access on the prior WASM artifact. The rebuilt carriers passed both probes with the globals patched after loading. The focused suites also cover prototype setters, inherited read-only properties, detached constructor prototypes, stream delivery, steering and compaction. Both Clippy gates, formatting and Rust boundaries passed.

The broader focused suites and abandoned-run retention probes passed on both backends. Type checking, generated surface checks, public API parity, getter traces and shared fixture digests passed.

## Interleaved comparisons

The smoke tool's built-in REGRESSION label uses its historical threshold. I checked the unrounded paired ratios against the option B thresholds. Both comparisons passed. WASM history-128 qualified for the microcase exception against int33c. Crossings exceeded the advisory ceilings on agent-wrapped, program-4, agent-3x4, team-3, team-12 and reuse on both carriers.

### Against int32y

```
native agent-3x4 7.3563 → 13.2933 ms/op 1.772x REGRESSION
native team-3 6.8898 → 11.8541 ms/op 1.743x REGRESSION
native program-4 4.8217 → 8.0580 ms/op 1.649x REGRESSION
native tool-dispatch 0.6001 → 0.6621 ms/op 1.133x
native history-128 0.0159 → 0.0154 ms/op 0.967x
native embedMany 4.6492 → 4.9296 ms/op 1.029x
wasm agent-3x4 9.2971 → 16.4432 ms/op 1.755x REGRESSION
wasm team-3 7.1692 → 11.9574 ms/op 1.664x REGRESSION
wasm program-4 5.7910 → 8.2924 ms/op 1.454x
wasm tool-dispatch 0.3439 → 0.3978 ms/op 1.156x
wasm history-128 0.0209 → 0.0186 ms/op 0.928x
wasm embedMany 5.0173 → 5.2547 ms/op 1.038x

```

### Against int33c

```
native agent-3x4 12.6170 → 12.4531 ms/op 0.979x
native team-3 11.1026 → 10.9468 ms/op 1.002x
native program-4 6.6754 → 6.7928 ms/op 1.000x
native tool-dispatch 0.3476 → 0.3518 ms/op 1.009x
native history-128 0.0179 → 0.0178 ms/op 1.011x
native embedMany 3.7470 → 3.7477 ms/op 1.007x
wasm agent-3x4 10.2410 → 10.5598 ms/op 1.020x
wasm team-3 9.0940 → 9.0237 ms/op 1.015x
wasm program-4 6.9754 → 7.1284 ms/op 1.031x
wasm tool-dispatch 0.3724 → 0.3859 ms/op 1.068x
wasm history-128 0.0147 → 0.0156 ms/op 1.176x
wasm embedMany 4.0576 → 4.2710 ms/op 1.045x
```

Both full suites passed. The initial forced-native run lost a Vitest worker without identifying the file or cause. A complete native rerun with worker exit logging passed on the same artifacts. The default suite passed on its first run.

## Slice report against 8cb97b4f

```
Base: 8cb97b4f   Head: worktree
Handwritten core TS: 8912 → 8627 (-285)   Files deleted: 0   Files added: 0
Debt (secondary): 2767 → 2538 (-229)
Allowlist added: none   Allowlist removed: none
Changed files: 17   Changed tests: 2
Crossings tool-dispatch: native 751 / WASM 568 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 656 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18599 / WASM 17640 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5852 / WASM 5514 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7310 / WASM 7540 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6749 / WASM 6771 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17225 / WASM 15987 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 1082 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4633 (ceiling 7686 / 6588)
```

## Slice report against efad681ca8fc2356f91ba3c112ab38911b83eb1f

```
Base: efad681ca8fc2356f91ba3c112ab38911b83eb1f   Head: worktree
Handwritten core TS: 8929 → 8627 (-302)   Files deleted: 1   Files added: 0
Debt (secondary): 2789 → 2538 (-251)
Allowlist added: none   Allowlist removed: none
Changed files: 20   Changed tests: 2
Deleted: internal/rust-host/run-stream-errors.ts
Crossings tool-dispatch: native 751 / WASM 568 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 656 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18599 / WASM 17640 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5852 / WASM 5514 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7310 / WASM 7540 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6749 / WASM 6771 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17225 / WASM 15987 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 1082 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4633 (ceiling 7686 / 6588)
```
