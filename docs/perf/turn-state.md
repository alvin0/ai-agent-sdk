# Turn and tool slot state

One scheduled tool slot currently enters a new Rust task for admission and another for commit. Each task emits an internal effect for work such as checking state, recording a result, and preparing publication. The SDK executor creates a JavaScript effect and waits for a JavaScript completion to hand the answer back to Rust. The diagnostic trace counts those operations alongside the actual tool and adapter callbacks.

The shared Rust slot driver should call typed admission, stage, and publication methods. Its wire port preserves the Cargo task protocol. The in-process SDK port calls the stage methods directly, retaining original errors as opaque host values until public settlement. Cancellation checkpoints continue to guard host callbacks and real teardown timers. A tool's Rust slot state persists across admission, authorization, execution, and ordered commit.

The existing mode setup, request summary, and progress policies can run in the Rust invocation that owns the facts. The port captures plain fields once, keeps opaque callback and history references, and publishes a single descriptor. Put typed progress counters and retry state on the turn owner so later tool calls do not read or revalidate an internal JavaScript record.

The tool scheduler should have no internal loopSlot task entries after this change. Compare agent and team operations, binding entries, outputs, and times on both backends before changing wire and companion milestones.

## Turn lifecycle

The SDK currently builds JavaScript closures for each transition of the portable turn driver. A work round travels through the resulting callback map as a pending object. Dispatch reads the same object back, and terminal handling follows another series of callbacks.

Use the portable turn driver directly with an in-process port. Keep the pending round, selected completion candidate, and original error on the Rust turn owner. A work result selects retry, dispatch, or stop with an enum. A hook result selects continue, end, or yield. Cargo uses a wire adapter over these same decisions. The SDK should stop calling agentTurnTask for runTurn and agent runs. JavaScript still provides model streams, user tools, and hook execution.

## Tool stages and limits

Scheduled slots share an immutable Rust step descriptor. It carries checked limits and the references needed for program execution. A nested program receives one JavaScript descriptor when it starts. A regular tool slot reads its duration, teardown deadline, and output bounds directly from the shared step.

The scheduled slot owns the current authorization, result, in-flight user callback, and observed settlement. A weak continuation writes the authorization or result into the live Rust slot and releases its reference when the slot ends. The nested-program adapter continues to use the same stage operations through its existing callback interface. Both paths preserve settlement of the underlying operation during cancellation and the public rejection value.

When a checkpoint callback is absent, the Rust slot advances through one microtask and checks cancellation in the driver. It does not create a deferred promise, attach a cancellation race, or materialize a checkpoint record.
