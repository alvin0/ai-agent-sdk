# Unified crossings and integration smoke

Target the offline measurement scripts. Share fixtures between the deterministic crossing probe and the short integration smoke, with no SDK or allowlist changes. Count only the operation after setup. Compare the same fixtures on the archived control and current carriers. Keep the smoke baseline separate from the crossing ceilings.

## Reproduction

Run `node scripts/perf/crossings.mjs --out counts.json` on the built checkout. To use an archive, pass `--prior DIR` containing the matching package dist, sdk.node and sdk-wasm. To establish the ceilings, run with the int32y archive and append `--ceilings docs/perf/crossing-ceilings.json`. Keep the ceiling file fixed for candidate measurements.

The probe uses a fresh process per workload and backend. Linux needs perf with the current Node executable’s napi uprobes registered, mkfifo and nm. The worker waits for perf to acknowledge enable and disable so loading, setup, warm-up, output validation and shutdown stay outside the native counter. The poll tracepoint belongs to the kernel network stack and is excluded. The WASM worker counts calls through the import object. Named totals include binding exports, constructors, prototype methods and the installed tool and session flow callbacks. The probe asserts repeatable named totals, WASM counts and stable workload outputs. Native totals include any finalizers that run inside the window.

The [control](wire-int32y.json) used the archived int32y dist and matching carriers. Independent probe runs matched byte for byte. The [candidate](wire-int33a.json) uses int33a with the workflow reset.

## Integration smoke

Run `node scripts/perf/p1-smoke.mjs` with built carriers. Each backend runs in its own process, with the same offline fixture checks as the crossing probe. The measurement is the median of round means in milliseconds per operation. Set `P1_AGENT_ROUNDS` to override the small default. A strict threshold breach fails the comparison and keeps the old baseline. Pass `--record` to initialize or advance the baseline on success, and `--baseline PATH` to test recording separately. The initial baseline uses the previous integrated int32y archive. A deliberately low temporary baseline failed and remained byte-identical. A passing comparison updated the temporary file.

## Candidate report

The measurement-only change exposes pre-existing ceiling failures on both backends. The report exits with the expected over-ceiling status. This is not a passing conversion gate. The tool and embedding workloads remain below the limits.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8744 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2780 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 3   Changed tests: 0
Crossings tool-dispatch: native 768 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 867 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 35322 / WASM 28047 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7400 / WASM 5764 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10742 / WASM 9312 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6925 / WASM 6616 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17104 / WASM 15409 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1288 / WASM 1189 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Verification

Repeated int33a runs against archived and in-place carriers were byte-identical. The integration smoke passed against the previous recorded control. Workspace and WASM Clippy, formatting, boundaries, focused native and WASM suites, pinned shared fixture digests, getter logs, public API parity and the full forced-native and default suites passed. API parity used matching archived package sets.
