# Arch 6b — shipped member diagnostics

Rust formats the complete source label for non-callable members and constructs
the error with the captured TypeError. Callable throws and runtimes without
diagnostics retain their original invocation error. Native nullish reads
still use the engine. Close skips nullish execution signals.

The first packaged test exposed a second minified name inside the around host.
It now reads the method once before context construction and forwards only
the invalid case to Rust. The agent exposes AgentRunError with the exact
hook.call message. Parser and catalog assertions also match complete strings.

Both forced backends passed all focused tests, including the direct labels,
intrinsic constructor, getter order and nullish cleanup. Formatting, workspace
and wasm32 Clippy, boundaries, TypeScript and workspace build passed.
No timing rerun requested for the unchanged binding success path.

~~~
Base: e79635c22a7e58d2ecdbebd188bdb6e00a11490b   Head: worktree
Handwritten core TS: 8408 → 8340 (-68)   Files deleted: 0   Files added: 0
Debt (secondary): 2658 → 2584 (-74)
Allowlist added: none   Allowlist removed: none
Changed files: 11   Changed tests: 4
~~~
