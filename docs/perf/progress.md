# Migration progress log

One short block per chunk or integration, about 15 lines: the `scripts/perf/slice-report.mjs` output, the gate table and links. Details are in [slices/](slices/). The full history up to 2026-12-21 is in [archive/progress-to-2026-12-21.md](archive/progress-to-2026-12-21.md), with the [wire](archive/progress-wire.md) and [runtime](archive/progress-runtime.md) logs alongside it.

## int33a — bec4a958 (2026-12-21)

```
Base: ed097374 (int32z)   Head: bec4a958
Handwritten core TS: 10269 → 8744 (-1525)   Files deleted: 4   Files added: 1
Debt (secondary): 4785 → 2691 (-2094)
Deleted: program-authority.ts, run-effect-logger.ts, tool-arguments.ts, tool-expiry.ts
```

- **Chunks:** arch-2/3 (3b73a006), wire-3 (49fd8b30), runtime-3b/4 (0e8d44b3); core ABI 948.
- **Allowlist audit:** 16 of 18 additions accepted. `run-turn-input.ts` and `run-turn-port.ts` were rejected and are charged again, so debt is 2,780.
- **Gate:** not run yet. int47 (int32z) failed on the missing CLI tsdown entry and two Rust files over 400 lines; both are fixed in int33a. Open blocker: the runtime-4 specialty-redirect regression, to be fixed in runtime-4b.
