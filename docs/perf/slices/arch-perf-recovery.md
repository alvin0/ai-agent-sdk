# Tool callback packets

Scope is tool_flow and its private callback, execution and program ports, including tool-specific policy wave dispatch. Reuse the scheduler's issued action as the packet, with the host retaining the callback capabilities. Keep the Rust timer and reply decisions. Avoid binding an entry for every promise leg or rebuilding the child host through member operations. Remove the extra descriptorGraph binding entry per result and nested argument while retaining the same descriptor walk at the user boundary. See [the operation profile](arch-perf-profile.md).

## Needs redesign

The untimed policy wave now passes its existing scheduler packet to the registered port. The host retains callback handles and constructs continuation promises where user code can retain them. The Rust scheduler still decides which action runs and tracks timeouts. Around and before invoke the real methods directly. The callback lifetime still requires a fresh next function. The indexed launch passes the current tools handle with the effect. Instrumented launches retain their measurement boundary.

The change reduced wrapped-agent and program crossings but missed the ceiling. It also increased handwritten TypeScript. The remaining per-action dispatch, live argument validation and completion paths still cross repeatedly. Team traffic was unchanged. The profile shows publication alone exceeding the whole-agent budgets on this base. This isolated lane run excludes the parallel wire and runtime changes.

Stop here for the maintainer decision on restoring the int32y receipt design. This checkpoint is evidence only. No conversion should resume on this result.

## Slice report

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8828 (+84)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2802 (+22)
Allowlist added: none   Allowlist removed: none
Changed files: 40   Changed tests: 3
Crossings tool-dispatch: native 751 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 30950 / WASM 25719 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 6820 / WASM 5616 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10103 / WASM 9072 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6925 / WASM 6616 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17104 / WASM 15409 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1288 / WASM 1189 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Interleaved paired smoke

The following lines are the smoke runner's output for the gated workloads against /tmp/w75/b1base. Each run used P1_AGENT_ROUNDS=7. The ratio is the median of paired ratios.

```text
native agent-3x4 14.6894 → 26.5039 ms/op 1.677x REGRESSION
native team-3 11.7566 → 20.5925 ms/op 1.752x REGRESSION
native program-4 8.3608 → 14.5398 ms/op 1.738x REGRESSION
wasm agent-3x4 17.6157 → 31.5391 ms/op 1.656x REGRESSION
wasm team-3 13.7294 → 22.4137 ms/op 1.551x REGRESSION
wasm program-4 10.9334 → 16.2062 ms/op 1.545x REGRESSION

native agent-3x4 13.4448 → 26.6008 ms/op 2.042x REGRESSION
native team-3 11.8446 → 20.8772 ms/op 1.707x REGRESSION
native program-4 8.7722 → 14.7853 ms/op 1.685x REGRESSION
wasm agent-3x4 19.7500 → 32.0664 ms/op 1.619x REGRESSION
wasm team-3 13.6969 → 22.3044 ms/op 1.621x REGRESSION
wasm program-4 11.0129 → 16.9444 ms/op 1.542x REGRESSION

native agent-3x4 14.7095 → 26.2651 ms/op 1.896x REGRESSION
native team-3 10.1573 → 20.5026 ms/op 1.827x REGRESSION
native program-4 8.4913 → 14.9574 ms/op 1.794x REGRESSION
wasm agent-3x4 19.7985 → 32.8371 ms/op 1.656x REGRESSION
wasm team-3 13.3079 → 21.3244 ms/op 1.680x REGRESSION
wasm program-4 10.2197 → 16.2252 ms/op 1.574x REGRESSION

```

## Correctness and artifacts

The focused suites, shared fixtures, digests, getter and public read logs, API and edge checks, Rust parity tests, boundaries, TypeScript, generated types, formatting and both strict Clippy checks passed. The default suite passed. The first full native run timed out in the multi-agent benchmark and research soak during the same interruption. The following soak seed failed with offline-provider output and database errors. A fresh full native retry with the original timeouts passed.

The evidence bundle has a separate name from the correctness delivery. The companion arch-packet-counts.json contains named and low-level counts per workload and backend. The paired samples are in the smoke JSON files alongside it. This checkpoint does not qualify for integration.
