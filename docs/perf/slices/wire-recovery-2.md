# Wire recovery, second attempt

## Scope and mechanism

The [initial profile](wire-perf-profile.md) found that the publication consumer crossed the binding for each step and then read each property, effect and reply again. The recovery target is to remove the normal runEffects.publication entry entirely and keep the number of host calls for reply classification independent of the number of replies and chunks.

Rust now selects dispatch when it serializes the step, after decorating it with observation data. The publication carries the selected operation and optional ordered notifications together. The consumer performs the requested calls and forwards the same packet through the existing synchronous or abortable promise path. It reuses a per-run receiver for ordinary batches. The Rust owner switches the capability handle back to the policy-aware dispatcher while a tool policy needs closing. Commits, cleanup and hook timing keep their special resume semantics. Admission rejection and control inputs without a dispatch receipt retain the live error path.

At completion the host projects internal discriminants and EOF flags into one string. A cached Rust entry selects the receipt scope for the whole batch. Reply objects, user data and model chunks never enter that classifier. Projection work is linear in the number of replies. Crossings for classification are fixed. This does not remove the cost of invoking the individual tool and model capabilities or the independent session and team drivers.

## Checks

Both strict Clippy commands, formatting, boundaries and the Rust publication tests passed. The added tests exercise special resume selection, whole-batch scope priority, synchronous notification order and abort metadata ordering.

Generated public types, TypeScript, API parity and focused tests passed on the rebuilt carriers. Shared fixture digests matched each other and the prior run. Getter logs and pinned outputs matched after separating out binding counts. Both retention probes released the abandoned pull, hook and checkpoint.

The first full native run inherited the checkpoint repository's Git environment, which redirected the release-plan test's temporary repository. The entire forced-native suite passed after clearing those overrides. The full default suite passed as well. The test's empty commit is excluded from this checkpoint.

## Verdict

**Needs redesign.** The wire-only checkout missed both the crossing ceilings and the interleaved timing target on both carriers. This is a checkpoint for review. Under the approved stop-loss rule, the next decision belongs to the maintainer on whether to roll the hot loops back to the int32y receipt design. This checkout does not include concurrent runtime and arch recovery work.

The named-entry breakdown from `crossings.mjs --detail` confirms that the normal runEffects.publication entry disappeared on agent-3x4 and program-4. Named entries do not include direct callbacks such as publicationScope. Their imports still contribute to low-level totals outside named entries, so the disappearance of a named entry overstates savings. sessionFlow.invoke and managedFlow.invoke remain prominent on team-3. On program-4 the largest named import cost is runEffects.openTurn. See [raw counts](wire-recovery-2-counts.json) for named and low-level totals.

## Slice report

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8808 (+64)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2780 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 25   Changed tests: 1
Crossings tool-dispatch: native 768 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 867 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 23196 / WASM 18486 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 6453 / WASM 4982 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8102 / WASM 7275 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6198 / WASM 6059 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 14748 / WASM 13601 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1106 / WASM 1049 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Interleaved comparison

Each invocation of `P1_AGENT_ROUNDS=7 node scripts/perf/p1-smoke.mjs --prior /tmp/w75/b1base` used a separate record file. The prior archive is int32y. Ratios are current time divided by prior time. The final column is the median of the paired ratios. All invocations flagged regressions.

| Backend | Workload | A/B 1 | A/B 2 | A/B 3 | Median |
| --- | --- | ---: | ---: | ---: | ---: |
| native | agent-3x4 | 1.972× | 1.510× | 1.729× | 1.729× |
| native | team-3 | 1.770× | 1.545× | 1.549× | 1.549× |
| native | program-4 | 1.548× | 1.693× | 1.635× | 1.635× |
| native | tool-dispatch | 1.127× | 1.125× | 1.004× | 1.125× |
| native | history-128 | 1.200× | 1.048× | 1.062× | 1.062× |
| native | embedMany | 1.042× | 1.006× | 0.985× | 1.006× |
| wasm | agent-3x4 | 1.573× | 1.788× | 1.649× | 1.649× |
| wasm | team-3 | 1.439× | 1.557× | 1.658× | 1.557× |
| wasm | program-4 | 1.440× | 1.405× | 1.526× | 1.440× |
| wasm | tool-dispatch | 1.118× | 1.164× | 1.183× | 1.164× |
| wasm | history-128 | 0.981× | 0.777× | 1.214× | 0.981× |
| wasm | embedMany | 0.974× | 1.048× | 1.099× | 1.048× |
