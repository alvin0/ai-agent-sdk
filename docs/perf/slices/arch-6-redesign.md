# Native agent tool batch redesign request

Arch-6 missed the int32y time limit twice. The first implementation bound lease
methods on each run. The second called them directly from Rust and removed
the prepareCall round trip. The paired timings and crossing reports are in
[m5b-arch-6](m5b-arch-6.md). The second build crossed less but still missed.

## Profile

The native agent-3x4 CPU profile puts the most samples in the resumeTurn
wrapper, which includes native work. Other sampled frames include effect
binding, the tool execution wrapper and adapter selection. Named entries show
that each indexed call still enters toolFlow.execute after the engine has
already prepared the call in Rust. Each run creates lease callbacks before
knowing whether a timer, replacement or around hook needs them. Direct lease
dispatch removed one nested entry but left per-call port creation, context
reads, render callbacks and receipt translation. The CPU profile cannot
separate native time under resumeTurn. Treat these costs as hypotheses to
check separately with the same fixture.

## Proposed mechanism for review

Give the Rust tool effect driver a batch of consecutive indexed executeTool
effects from the same wave. Keep its cursor, receipt slots and completion
state in Rust. Capture one execution host at setup. For each eligible call,
prepare in Rust and call a single host method that creates the public
ToolRunContext and invokes the callback. Return the live result directly
to Rust for render and receipt selection. Remove the per-call port and
nested toolFlow.execute entry for that path. Emit one ordered receipt batch
to the existing wave consumer. Use lazy lease bindings for teardown and
replacement. Leave the session driver and publication unchanged.

Stop batching at any effect that requires a policy decision, work timing,
a program, or a changed authority. Never read a later definition or argument
before its original position. Preserve the current synchronous completion
path and the order of promise adoption, faults, abort checks and cleanup.
Keep the captured catalog lookup and the live JSON parser. Compare mixed
sync/async getter logs, throwing callbacks, reentrancy, API hashes and
fixture digests on both carriers. Check the named breakdown for nested
entries and rerun both interleaved comparisons before delivery.

Approval is required under WORKFLOW D4 before implementing this design.
