# Program authority, registry lookup and tool hooks

Target the handwritten program host and admission path, adapter lookup, member diagnostics and around-hook lifecycle. The public definition, registry and nested modules are generated. The series starts directly from accepted cold1.

Rust owns child cancellation, deadline choice, lazy policy and around ports, catalog generation caching, question replies and adapter eligibility. The host retains live callback imports, the async question method and its handle cleanup. Detached requests share the same mailbox and request counter with their initiating hook. Rust formats non-callable TypeErrors from full source labels. The remaining member helper only triggers the engine's nullish property read.

The dist test exercises preparation through the public catalog and parser paths. Additional cases pin selector short-circuiting, failed generation retries, getter order and detached cleanup on both resume outcomes.

The first full suite exposed an extra generic dispatch for each typed adapter lookup. Construction now installs shared adapter and transport entries. The entries inspect current middleware, registrations and method identities on every lookup. The original registry parity assertion remains unchanged and runs in the focused set.

## Measurements

Run `node scripts/perf/slice-report.mjs --base m5b-arch-cold1 --counts m5b-arch-5-counts.json` with the attached counts. Both backends exceed the crossing warnings for agent-wrapped, program-4, agent-3x4, team-3, team-12 and reuse.

~~~
Base: m5b-arch-cold1   Head: worktree
Handwritten core TS: 8976 → 8723 (-253)   Files deleted: 0   Files added: 0
Debt (secondary): 2834 → 2729 (-105)
Allowlist added: none   Allowlist removed: none
Changed files: 18   Changed tests: 4
Crossings tool-dispatch: native 749 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 21608 / WASM 18551 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 6497 / WASM 5366 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8107 / WASM 7520 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7274 / WASM 6703 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 18839 / WASM 16144 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1193 / WASM 1105 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4320 / WASM 4185 (ceiling 7686 / 6588)
~~~

## Interleaved P1 smoke

Both comparisons pass the updated limits. The harness still prints REGRESSION at its older threshold. Ratios are medians of paired samples.

### Against int33c

~~~
native agent-3x4 18.3852 → 18.4130 ms/op 1.019x
native team-3 18.5186 → 18.2836 ms/op 0.997x
native program-4 12.5740 → 13.3548 ms/op 1.059x
native tool-dispatch 0.9917 → 0.9720 ms/op 0.982x
native history-128 0.0525 → 0.0504 ms/op 0.917x
native embedMany 8.1954 → 8.1469 ms/op 0.995x
wasm agent-3x4 24.1600 → 24.1169 ms/op 1.008x
wasm team-3 19.3075 → 19.7088 ms/op 1.024x
wasm program-4 13.3919 → 13.7974 ms/op 1.040x
wasm tool-dispatch 0.8093 → 0.7899 ms/op 0.982x
wasm history-128 0.0761 → 0.0818 ms/op 1.070x
wasm embedMany 8.1862 → 8.3343 ms/op 1.020x
~~~

### Against int32y

~~~
native agent-3x4 10.9593 → 21.8215 ms/op 1.931x REGRESSION
native team-3 9.6047 → 18.7561 ms/op 1.900x REGRESSION
native program-4 7.7495 → 13.7727 ms/op 1.745x REGRESSION
native tool-dispatch 0.9095 → 0.9939 ms/op 1.089x
native history-128 0.0842 → 0.0803 ms/op 0.951x
native embedMany 7.8351 → 8.3187 ms/op 1.059x
wasm agent-3x4 14.4109 → 24.6506 ms/op 1.691x REGRESSION
wasm team-3 12.1935 → 20.1757 ms/op 1.664x REGRESSION
wasm program-4 9.1990 → 14.0560 ms/op 1.529x REGRESSION
wasm tool-dispatch 0.7494 → 0.8390 ms/op 1.118x
wasm history-128 0.0816 → 0.0922 ms/op 1.150x
wasm embedMany 8.7261 → 8.8845 ms/op 1.029x
~~~

## Verification status

Blocked on timeouts. The default suite's affected files all passed together on the permitted single-worker rerun. The forced-native suite timed out in embedding observation and image retention, and the focused WASM suite timed out in embedding observation. Those timeouts persisted on the permitted file reruns. No time limits were changed.

Formatting, workspace and WASM Clippy, Rust boundaries, generated files, type checking, workspace and CLI builds, API parity, shared fixtures, digest checks, getter logs, edge checks, focused native tests, targeted Rust tests and registry parity passed. Registry lookup passed on both backends. No delivery marker was issued.
