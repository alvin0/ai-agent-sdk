# Arch 7 — tool setup and child delivery

Based on arch-6b (fd727f43). The resume-boundary experiment stays queued
for optimization. The definition, nested API, both registries and hook
registry are generated on this base. Their generators and the debt allowlist
are unchanged. Provider activation already delegates to Rust.

Rust now captures registry defaults and lifecycle metadata, owns background
hook state, selects single-tool execution and handles completion. The host
retains the public wrappers, real timer and promise operations. Child delivery
keeps tickets across suspension and releases around callbacks on failure.
Around settlements look up the timer at completion. Tests exercise hook
getter order, opaque metadata, isolated inboxes, synchronous and asynchronous
child delivery, ticket stability and rejection cleanup.

## Slice report

~~~
Base: fd727f43   Head: worktree
Handwritten core TS: 8340 → 8087 (-253)   Files deleted: 1   Files added: 0
Debt (secondary): 2584 → 2529 (-55)
Allowlist added: none   Allowlist removed: none
Changed files: 25   Changed tests: 1
Deleted: agent/tool/single-selection.ts
Crossings tool-dispatch: native 787 / WASM 592 (ceiling 1472 / 1002)
Crossings tool-around: native 889 / WASM 679 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 27024 / WASM 23355 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7740 / WASM 6498 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8893 / WASM 8421 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7717 / WASM 7091 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19885 / WASM 17000 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1271 / WASM 1173 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4317 / WASM 4185 (ceiling 7686 / 6588)
~~~

Crossing overruns above are warnings on both backends. The accompanying
counts JSON includes named calls per operation.

## Verification

Formatting, both Clippy gates, boundaries, TypeScript, generated files,
workspace and CLI builds, public API, edge, shared fixtures, digests, getter
logs, Rust tests and registry parity passed. Full and focused native passed.
Focused WASM timed out in embedding observation. The default suite hit the
same five-second timeout and the image-retention timeout. Both affected
default files passed on a serial rerun and the isolated WASM file passed.
No timeout extensions were used.

## Interleaved smoke against int33d

The archived native and WASM binaries matched wire6b/int33d byte for byte.
The first run exceeded the limit on native program-4. A longer confirmation
after the full suites passed on all workloads. The median paired ratio
for native program-4 across both runs was 1.147×, close to the 1.15× limit.
Both sets of raw pairs are included in the evidence archive.

Initial 101 rounds

~~~
native agent-3x4 17.9788 → 19.3424 ms/op 1.073x
native team-3 15.6569 → 16.7714 ms/op 1.065x
native program-4 11.2522 → 13.0321 ms/op 1.162x
native tool-dispatch 0.8117 → 0.8562 ms/op 1.041x
native history-128 0.0132 → 0.0138 ms/op 1.030x
native embedMany 5.7609 → 5.6041 ms/op 1.004x
wasm agent-3x4 18.9610 → 20.0404 ms/op 1.056x
wasm team-3 16.2797 → 17.4126 ms/op 1.043x
wasm program-4 9.8979 → 11.0543 ms/op 1.121x
wasm tool-dispatch 0.6240 → 0.6684 ms/op 1.067x
wasm history-128 0.0165 → 0.0159 ms/op 1.004x
wasm embedMany 6.6718 → 6.7926 ms/op 0.997x
~~~

Confirmation with 301 rounds

~~~
native agent-3x4 10.9663 → 11.6065 ms/op 1.073x
native team-3 9.9714 → 10.7065 ms/op 1.063x
native program-4 6.8916 → 7.9891 ms/op 1.145x
native tool-dispatch 0.4617 → 0.4879 ms/op 1.049x
native history-128 0.0164 → 0.0151 ms/op 0.890x
native embedMany 4.9577 → 5.0053 ms/op 1.006x
wasm agent-3x4 13.4097 → 14.8013 ms/op 1.089x
wasm team-3 14.4312 → 15.1486 ms/op 1.045x
wasm program-4 8.5782 → 9.5219 ms/op 1.125x
wasm tool-dispatch 0.4021 → 0.4147 ms/op 1.067x
wasm history-128 0.0178 → 0.0164 ms/op 0.960x
wasm embedMany 5.9732 → 6.0427 ms/op 1.009x
~~~
