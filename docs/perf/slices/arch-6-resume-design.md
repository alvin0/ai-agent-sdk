# Arch-6 native agent resume design request

## Evidence and scope

The [wave trials](m5b-arch-6.md) both passed against int33d and missed
the stricter native agent-3x4 limit against int32y. The previous CPU
profile concentrated samples under resumeTurn. The current named entry
trace still includes AgentSessionEngine.resumeTurn and sessionFlow.invoke.
It no longer contains a nested toolFlow.execute entry for this fixture.
Reducing temporary execution records lowered crossings but left the time
limit unmet. The trace alone cannot separate native work from JS work
within a resume.

The fixture uses an exclusive tool. In run_engine/schedule.rs the scheduler
issues ExecuteTool and waits for its single completion. The next tool can
depend on this receipt and on intervening publication. The wave cursor has
no later row to amortize in this case. Reading the rest of the model's
calls in advance would change observable behavior.

## Proposed experiment requiring runtime and wire coordination

Instrument a local diagnostic build with inclusive and self time for
receipt encoding, tool issue, result validation, scheduler resume and
publication. Compare with int32y using identical offline inputs. If the
round trip through receipt encoding dominates, specialize the internal
resume boundary for an immediately completed indexed tool. Construct the
typed completion in Rust and return it to the scheduler within the same
resume. Keep the live value until the existing validator has consumed it.
Reuse the existing scheduler transition and interrupt checks. Yield at the
first publication, promise, timer, policy, program, authority change or
host-visible boundary. Do not cross a user callback while holding a borrow
of the session. Retain the current path for suspended and reentrant work.

Validate identical traces for getter order, synchronous throw, cancellation
from execute, nested calls and retained context mutation. Compare the full
offline digests, paired smoke results and crossing report against the same
controls before any delivery. No scheduler or publication edits have been
made as part of this request.
