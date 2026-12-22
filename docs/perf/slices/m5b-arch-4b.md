# Source-specific diagnostics and schema precedence

Generic member calls use their original invocation path. Only sites with a cited TypeScript expression pass an explicit label. The host calls through a local shadow holding the value Rust already read. The after callback, invocation port and around hook have distinct diagnostics. The history owners preserve the optional chain where it occurred in source.

## Archive comparison

I called the packaged tool definition API with and without an execute method using the int32y archive on native and WASM. Every failure had the SDK invalid-tool code and message `tool definition is invalid`. The throwing ownKeys trap ran once. Without execute the error had no cause. With execute the cause was the original thrown object. In both configurations an oversized schema retained a TypeError with `JSON data exceeds its byte bound` and a scalar retained a TypeError with `Expected a JSON object`.

The snapshot walk now records when validation itself rejects the value. Only exceptions raised by the host defer to the definition check. The source tests reuse the installed package's finalization setting and encoder when restoring source diagnostics.

## Verification

The packaged schema probes matched the archive on both backends. Both full suites passed. A focused native image retention test timed out under load and passed on its single retry with the original timeout. The focused WASM tests, getter and public-read traces, digest and shared fixtures, API and edge checks, generated types, TypeScript, Rust boundaries, formatting and both strict Clippy invocations passed.

This is a correctness repair under the performance stop. The workload ceilings remain open. The reset-base increase in handwritten TypeScript includes the source-expression shadows.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8771 (+27)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2807 (+27)
Allowlist added: none   Allowlist removed: none
Changed files: 31   Changed tests: 3
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 33315 / WASM 27735 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7335 / WASM 5764 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10547 / WASM 9312 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6925 / WASM 6616 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17104 / WASM 15409 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1288 / WASM 1189 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```
