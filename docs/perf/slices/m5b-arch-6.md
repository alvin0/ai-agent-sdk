# Arch 6

Target handwritten tool-admission and tool-definition-checks, registry-route-store,
run-tool-handles and run-tool-policy. The public definition, registries and nested
tool files are generated on int33d. Leave their declarations and generators alone.

The reviewer cleared the two timeout-only failures recorded in arch-5 for
delivery with a quiet integration rerun. This supersedes its hold.

## Before redesign approval under D3 and D4

The comparison base is f9a87d4a, arch-5 applied to int33d. The public wrappers
still use the generated declarations. Rust now captures descriptors, validates
schema facts, publishes immutable tools, routes registrations, maintains leases
and drives hook continuations. JS retains live callback receivers, exact UTF-16
route encoding, and asynchronous host adapters. No allowlist changes.

Native agent-3x4 exceeded the int32y limit in both trials. The direct Rust
path removed repeated preparation entries and lowered the call count but
did not recover enough time. The int33c comparison passed under the agreed
microcase exception for history-128. REGRESSION in the smoke logs reflects
the script's older threshold. Both carriers warn on agent-wrapped, program-4,
agent-3x4, team-3, team-12 and reuse. See [redesign request](arch-6-redesign.md).

The first trial's default suite overlapped the callback contract change.
It ran updated TypeScript with stale WASM and failed with an undefined
callback. The final trial rebuilds both carriers before running the suites.

## First trial
### Slice report against arch-5 on int33d

~~~text
Base: arch6-base   Head: worktree
Handwritten core TS: 8676 → 8423 (-253)   Files deleted: 1   Files added: 0
Debt (secondary): 2677 → 2608 (-69)
Allowlist added: none   Allowlist removed: none
Changed files: 18   Changed tests: 2
Deleted: internal/rust-host/tool-definition-checks.ts
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 846 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 25871 / WASM 21953 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7331 / WASM 6110 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 9134 / WASM 8363 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7914 / WASM 7223 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 20523 / WASM 17438 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1320 / WASM 1207 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4330 / WASM 4185 (ceiling 7686 / 6588)
~~~

### Interleaved against int33c

~~~text
native agent-3x4 7.7539 → 7.9249 ms/op 1.044x
native team-3 6.8138 → 7.0756 ms/op 1.045x
native program-4 4.7471 → 5.0861 ms/op 1.093x
native tool-dispatch 0.2985 → 0.2931 ms/op 0.977x
native history-128 0.0117 → 0.0118 ms/op 0.974x
native embedMany 2.9585 → 2.9439 ms/op 0.998x
wasm agent-3x4 7.7140 → 8.1661 ms/op 1.066x
wasm team-3 6.7536 → 6.9820 ms/op 1.039x
wasm program-4 4.4455 → 4.7117 ms/op 1.071x
wasm tool-dispatch 0.1819 → 0.1812 ms/op 0.995x
wasm history-128 0.0114 → 0.0114 ms/op 0.971x
wasm embedMany 2.9618 → 2.9965 ms/op 1.014x
~~~

### Interleaved against int32y

~~~text
native agent-3x4 3.9238 → 8.0481 ms/op 2.065x REGRESSION
native team-3 3.7723 → 7.1944 ms/op 1.939x REGRESSION
native program-4 2.8784 → 5.2488 ms/op 1.847x REGRESSION
native tool-dispatch 0.2803 → 0.3013 ms/op 1.076x
native history-128 0.0103 → 0.0117 ms/op 1.095x
native embedMany 2.8131 → 2.9296 ms/op 1.043x
wasm agent-3x4 4.7202 → 8.1727 ms/op 1.771x REGRESSION
wasm team-3 4.4235 → 7.1638 ms/op 1.627x REGRESSION
wasm program-4 3.2186 → 4.8787 ms/op 1.538x REGRESSION
wasm tool-dispatch 0.1863 → 0.1868 ms/op 1.025x
wasm history-128 0.0123 → 0.0131 ms/op 0.968x
wasm embedMany 2.9312 → 3.0054 ms/op 1.020x
~~~

## Direct Rust lease dispatch
### Slice report against arch-5 on int33d

~~~text
Base: arch6-base   Head: worktree
Handwritten core TS: 8676 → 8423 (-253)   Files deleted: 1   Files added: 0
Debt (secondary): 2677 → 2608 (-69)
Allowlist added: none   Allowlist removed: none
Changed files: 20   Changed tests: 2
Deleted: internal/rust-host/tool-definition-checks.ts
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 846 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 25234 / WASM 21539 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7229 / WASM 6064 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8831 / WASM 8237 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7749 / WASM 7103 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19998 / WASM 17048 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1283 / WASM 1177 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4317 / WASM 4185 (ceiling 7686 / 6588)
~~~

### Interleaved against int33c

~~~text
native agent-3x4 7.4860 → 7.9815 ms/op 1.074x
native team-3 6.8611 → 7.1408 ms/op 1.048x
native program-4 4.6443 → 5.1473 ms/op 1.107x
native tool-dispatch 0.3018 → 0.3025 ms/op 1.004x
native history-128 0.0101 → 0.0119 ms/op 1.278x
native embedMany 3.0742 → 3.1085 ms/op 1.005x
wasm agent-3x4 7.7427 → 8.0655 ms/op 1.061x
wasm team-3 6.7348 → 6.9728 ms/op 1.035x
wasm program-4 4.4741 → 4.7414 ms/op 1.073x
wasm tool-dispatch 0.1785 → 0.1798 ms/op 1.008x
wasm history-128 0.0116 → 0.0113 ms/op 0.999x
wasm embedMany 3.0135 → 3.0253 ms/op 1.000x
~~~

### Interleaved against int32y

~~~text
native agent-3x4 3.8191 → 8.0028 ms/op 2.108x REGRESSION
native team-3 3.6733 → 7.0743 ms/op 1.952x REGRESSION
native program-4 2.7116 → 5.1568 ms/op 1.899x REGRESSION
native tool-dispatch 0.2692 → 0.2904 ms/op 1.079x
native history-128 0.0125 → 0.0145 ms/op 1.149x
native embedMany 2.8002 → 3.0294 ms/op 1.059x
wasm agent-3x4 4.5532 → 8.0067 ms/op 1.749x REGRESSION
wasm team-3 4.3079 → 7.0530 ms/op 1.626x REGRESSION
wasm program-4 3.1344 → 4.8085 ms/op 1.534x REGRESSION
wasm tool-dispatch 0.1772 → 0.1851 ms/op 1.068x
wasm history-128 0.0126 → 0.0147 ms/op 1.109x
wasm embedMany 2.9696 → 3.0396 ms/op 1.026x
~~~

## Final verification

On the matched direct-dispatch build, the full forced-native and default
suites both passed. Focused native and WASM suites passed, including live
Reflect.get, inherited methods, opaque keys and unpaired surrogate tests.
Getter traces matched the prior archive. Shared fixtures, pinned digests,
API parity, edge, type checking, generated output, workspace and CLI builds,
Rust boundaries, formatting, both strict Clippy commands, targeted Rust
tests and registry parity passed. Timing remains the only blocking gate.
The review bundle includes arch-5 on int33d. No delivery marker was issued.

## Approved redesign

The reviewer reopened the native agent target after approving the
[batch design](arch-6-redesign.md). The results below supersede the earlier
trials. The comparison for source size remains arch-5 applied to int33d.

Rust walks each issued wave in order and retains the catalog, argument leases,
parser and execution host across adjacent indexed calls. It checks the current
catalog and lease identity before reuse. Calls with timing or policy handling
go through the individual path. Program calls and failures end reuse.
Each lookup still happens at its original position, including after a
synchronous callback changes the next catalog entry. Exclusive execution
still issues singleton waves. Combining these across scheduler boundaries
would read subsequent arguments before the preceding receipt was applied.

The shared host constructs ToolRunContext, binds the nested port and calls
the tool. Rust receives the live result, adopts promises, selects render
and failure receipts and returns the ordered slots to the existing host
consumer. Store, capability and release now enter Rust on demand. Approval
setup and around lease creation and retirement moved into the run driver.

Restored the engine-generated member diagnostics and the original invocation
error when the diagnostic is absent. The shadow switch preserves the source
expressions and uses the already-read value. Follow uses the optional
execution listener expression while close uses the direct expression.
The mixed-wave test covers a pending first call, synchronous catalog
replacement, a thrown second call and a synchronous third result.

The first verification process exceeded the memory cap during concurrent
builds. The restart serialized Cargo commands with CARGO_BUILD_JOBS=2 and
reused wire's int33d archive. Both focused suites, pinned digests and shared
fixtures passed, along with TypeScript, generated declarations, public API,
edge, boundaries, workspace and CLI checks.

### Initial wave implementation at 338edc03

The int33d comparison passed. Native agent-3x4 exceeded the stricter int32y target. Comparisons below are against int33d followed by int32y.

~~~
Base: arch6-base   Head: worktree
Handwritten core TS: 8676 → 8408 (-268)   Files deleted: 1   Files added: 0
Debt (secondary): 2677 → 2658 (-19)
Allowlist added: none   Allowlist removed: none
Changed files: 34   Changed tests: 4
Deleted: internal/rust-host/tool-definition-checks.ts
Crossings tool-dispatch: native 751 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 846 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 26729 / WASM 23099 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7392 / WASM 6259 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 9122 / WASM 8693 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7737 / WASM 7087 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19959 / WASM 16996 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1278 / WASM 1173 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4317 / WASM 4185 (ceiling 7686 / 6588)
native agent-3x4 19.9626 → 21.8683 ms/op 1.110x
native team-3 13.4980 → 13.8788 ms/op 1.030x
native program-4 10.8017 → 11.8685 ms/op 1.098x
native tool-dispatch 0.6053 → 0.5957 ms/op 0.990x
native history-128 0.0350 → 0.0300 ms/op 0.863x
native embedMany 7.0288 → 6.9191 ms/op 0.990x
wasm agent-3x4 20.4955 → 20.3918 ms/op 1.077x
wasm team-3 16.5066 → 17.5924 ms/op 1.016x
wasm program-4 12.6654 → 13.9724 ms/op 1.103x
wasm tool-dispatch 0.3373 → 0.3564 ms/op 1.025x
wasm history-128 0.0184 → 0.0195 ms/op 1.090x
wasm embedMany 7.2118 → 7.5038 ms/op 1.009x
native agent-3x4 8.6899 → 16.4662 ms/op 1.988x REGRESSION
native team-3 7.0195 → 13.1323 ms/op 1.909x REGRESSION
native program-4 5.5966 → 9.9835 ms/op 1.802x REGRESSION
native tool-dispatch 0.5226 → 0.6021 ms/op 1.128x
native history-128 0.0171 → 0.0134 ms/op 0.868x
native embedMany 5.2048 → 5.3324 ms/op 1.054x
wasm agent-3x4 9.2922 → 16.7038 ms/op 1.795x REGRESSION
wasm team-3 7.3128 → 12.4975 ms/op 1.677x REGRESSION
wasm program-4 5.7099 → 9.1218 ms/op 1.586x REGRESSION
wasm tool-dispatch 0.3304 → 0.3788 ms/op 1.181x
wasm history-128 0.0179 → 0.0187 ms/op 1.145x
wasm embedMany 5.4313 → 5.5178 ms/op 1.029x
~~~

### Synchronous execution revision

Ready calls keep their arguments in Rust. The public preparation adapter still materializes the same object. The shared callback gets only the mutable context state on synchronous success. Promise adoption and failure handling retain the additional fields when needed. Single-effect requests use the individual entry directly.

Comparisons below are against int33d followed by int32y. Both revisions used the same interleaved smoke configuration and the same archived controls. The paired ratio column determines acceptance. The report lists crossing warnings.

~~~
Base: arch6-base   Head: worktree
Handwritten core TS: 8676 → 8408 (-268)   Files deleted: 1   Files added: 0
Debt (secondary): 2677 → 2658 (-19)
Allowlist added: none   Allowlist removed: none
Changed files: 34   Changed tests: 4
Deleted: internal/rust-host/tool-definition-checks.ts
Crossings tool-dispatch: native 751 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 846 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 26177 / WASM 22571 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7363 / WASM 6208 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8906 / WASM 8417 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7737 / WASM 7087 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19959 / WASM 16996 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1278 / WASM 1173 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4317 / WASM 4185 (ceiling 7686 / 6588)
native agent-3x4 14.2253 → 15.3435 ms/op 1.064x
native team-3 12.6161 → 13.7058 ms/op 1.069x
native program-4 9.2964 → 10.4956 ms/op 1.097x
native tool-dispatch 0.5988 → 0.6028 ms/op 1.029x
native history-128 0.0157 → 0.0168 ms/op 1.120x
native embedMany 5.7146 → 5.9230 ms/op 0.999x
wasm agent-3x4 18.4081 → 19.3782 ms/op 1.043x
wasm team-3 15.3225 → 15.8641 ms/op 1.030x
wasm program-4 10.0699 → 10.9057 ms/op 1.070x
wasm tool-dispatch 0.5048 → 0.5434 ms/op 1.016x
wasm history-128 0.0428 → 0.0407 ms/op 1.011x
wasm embedMany 6.7557 → 6.7094 ms/op 1.013x
native agent-3x4 8.9809 → 18.1556 ms/op 2.015x REGRESSION
native team-3 8.0583 → 15.5572 ms/op 1.933x REGRESSION
native program-4 5.9300 → 10.8264 ms/op 1.791x REGRESSION
native tool-dispatch 0.7506 → 0.8312 ms/op 1.119x
native history-128 0.0434 → 0.0280 ms/op 0.871x
native embedMany 6.2560 → 6.7602 ms/op 1.053x
wasm agent-3x4 10.9999 → 20.1752 ms/op 1.788x REGRESSION
wasm team-3 9.2671 → 15.8870 ms/op 1.703x REGRESSION
wasm program-4 6.8354 → 10.8277 ms/op 1.595x REGRESSION
wasm tool-dispatch 0.4325 → 0.4866 ms/op 1.133x
wasm history-128 0.0568 → 0.0521 ms/op 0.926x
wasm embedMany 6.4601 → 6.6870 ms/op 1.031x
~~~

### Decision after the two wave trials

All workloads passed against int33d. Native agent-3x4 missed the int32y
target in both trials. Its low-level crossings fell on both backends in
the second trial, without a corresponding improvement against int32y.
The timing difference between trials alone does not establish a slowdown.
The smoke program uses its own regression labels, while this decision uses
the reviewer's workload limits. D4 closes the goal pending the
[next design review](arch-6-resume-design.md). No delivery marker.

### Verification of the synchronous revision

Both strict Clippy commands and cargo fmt passed after extracting promise
adoption. Native and WASM passed the focused suites, pinned digests, shared
fixtures and getter comparisons against the archived int33d build. The
full forced-native and default Vitest runs passed with the usual skips.
Targeted Rust tests and registry parity passed. TypeScript, workspace and
CLI builds, boundary checks, generated declarations, public API and edge
checks passed. The performance hold remains in effect.

The reviewer subsequently accepted e79635c2 as a delivery candidate under
option B. The int33d comparison controls delivery. This supersedes the
hold above and defers the resume experiment to the optimization phase.
