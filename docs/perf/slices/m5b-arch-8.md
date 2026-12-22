# Arch 8

Base int33g-pre1 (02d77889), including the separate arch-7b follow-up in this comparison. Core ABI 974.

Rust selects the model, hook, checkpoint, maintenance and user-input actions and their completion handlers. It owns the model cursor's pending read, progress sample, timeout, interruption and late delivery rules. The JS host schedules the requested microtasks, holds iterator results and passes the active task and timing record with the event. Rust retains only scalar cursor state across callbacks.

Tool launches, nested attachments, lease settlement and synchronous replies now share the execution host. The batch no longer needs run-tool-batch.ts. Rust owns settlement order and failure handling. JS retains the promise and iterator operations, user callback receivers and literal projections. Option snapshots use literal spread or define own properties. The child packet builder and the suspended ticket have distinct slots. The regression test resumes two consecutive checkpoints.

The expanded arch-7b test exposed a WASM stack overflow on the parent when a large packed schema was passed to Array.of. Schema construction now bounds the initial argument list and appends the rest with indexed own properties. Only the embedding-observation and image-retention cases receive longer timeouts. No assertion in either case changed.

The development runs caught a child ticket overwriting the packet builder and an increase in low-level cursor reads. The final comparison uses the saved parent with both backends built serially. The crossing limits from int32y are warnings under option B.

## Verification by revision

Both d4330a14 and the cursor and task handle revision 739fb9c7 (documented in fbb92921) passed 1,955 focused tests per backend, the digest and fixture checks, formatting and both Clippy checks. The report below and the accompanying counts come from fbb92921. The reviewer accepted the remaining 30 additional native agent-3x4 calls. The earlier smoke completed on d4330a14. The later smoke timed out.

The final code at fb693a44 reads the live logging context directly instead of binding a callback. Formatting and both Clippy checks passed on this revision. The focused results and crossing counts above predate that change. Fresh WASM verification, paired smoke and full suites are deferred to opt-3 and the integration gate at reviewer request.

```
Base: 02d77889c5ffff95480e5ae3ea67c0a0da7b0f87   Head: worktree
Handwritten core TS: 7073 → 6823 (-250)   Files deleted: 1   Files added: 0
Debt (secondary): 2264 → 2212 (-52)
Allowlist added: none   Allowlist removed: none
Changed files: 62   Changed tests: 12
Deleted: internal/rust-host/run-tool-batch.ts
Crossings tool-dispatch: native 763 / WASM 591 (ceiling 1472 / 1002)
Crossings tool-around: native 894 / WASM 689 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 26027 / WASM 26805 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7377 / WASM 7152 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 9673 / WASM 10467 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 9335 / WASM 9823 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 24590 / WASM 23935 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1532 / WASM 1651 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4404 / WASM 4393 (ceiling 7686 / 6588)
```
