import { queueBindings } from "./run-team-setup-batch.ts"
import { agentPolicy } from "./agent-policy.ts"
import type { AgentTeam } from "../../agent/team/team.ts"
import type { ControlWake } from "./run-team-grants.ts"
import type { Wait } from "./run-team-grants.ts"
import { steeringScope, controlWaitScope } from "./run-team-scopes.ts"
import { waitForHost } from "./run-host-wait.ts"
import { waitDeadline } from "./run-team-limits.ts"

export function teamWaits(
  ensureSetup: (id: number) => Promise<unknown>,
  pendingFor: (id: number) => Promise<unknown> | undefined,
  nameOf: (id: number) => string | undefined,
) {
  let steering = new AbortController()
  function steer() {
    const previous = steering
    steering = new AbortController()
    previous.abort(new Error(agentPolicy<string>("teamPortSteer", null)))
  }
  function interruptibleWait(
    wait: Wait,
  ) {
    return async (targets: readonly number[], timing: number | null, signal: AbortSignal) => {
      const interrupt = steering.signal
      const scope = steeringScope(signal, interrupt)
      let wake: void | ControlWake = undefined
      try {
        wake = await wait(targets, timing, scope.signal)
      } catch (error) {
        if (agentPolicy<string>("teamPortInterrupt", [interrupt.aborted, signal.aborted, true, error === interrupt.reason]) === "throw") throw error
      } finally {
        scope.dispose()
      }
      return agentPolicy<string>("teamPortInterrupt", [interrupt.aborted, signal.aborted, false, false]) === "interrupted" ? "interrupted" as const : wake
    }
  }

  function waitForSetups(targets: readonly number[], signal: AbortSignal): Promise<void> {
    return waitForEffect(join(queueBindings().setupWait, targets.map(id => ensureSetup(id))), { signal })
  }
  function publicWaitMember(whenIdle: NonNullable<Parameters<AgentTeam["toolsFor"]>[2]>) {
    return async (targets: readonly number[], timing: number | null, signal: AbortSignal) =>
      waitForControl(targets.map(id => nameOf(id)), name => whenIdle(name, signal), timing, signal)
  }

  async function waitForLocalEffect(targets: readonly number[], timing: number | null, signal: AbortSignal) {
    return waitForControl(targets.map(id => pendingFor(id)), effect => effect.then(() => undefined, () => undefined), timing, signal)
  }

  return { waitForSetups, publicWaitMember, waitForLocalEffect, interruptibleWait, steer }
}

function join(mode: "all" | "any", pending: Promise<unknown>[]) {
  if (!pending.length) return undefined
  return mode === "all" ? Promise.allSettled(pending) : Promise.race(pending)
}

async function waitForControl<T>(
  handles: (T | undefined)[], invoke: (handle: T) => Promise<unknown>, timing: number | null, signal: AbortSignal,
): Promise<void | "timedOut"> {
  const { indices, mode, clock } = agentPolicy<{
    indices: number[]; mode: "all" | "any"; clock: "observe" | "deadline"
  }>("teamPortControlWait", [timing !== null, handles.map(handle => handle !== undefined)])
  const pending = join(mode, indices.map(i => invoke(handles[i]!)))
  if (clock === "observe") return waitForEffect(pending, { signal })
  signal.throwIfAborted()
  const scope = controlWaitScope(signal, timing!)
  const { deadline } = scope
  try {
    await waitForEffect(pending, { signal: scope.signal })
  } catch (error) {
    if (agentPolicy<string>("teamPortDeadline", [deadline.aborted, signal.aborted, deadline.reason === error]) === "throw") throw error
    return "timedOut"
  } finally {
    scope.dispose()
  }
  return undefined
}

export function waitForEffect(
  pending: Promise<unknown> | undefined, options?: { timeoutMs?: number; signal?: AbortSignal | undefined },
): Promise<void> {
  const signal = options?.signal
  signal?.throwIfAborted()
  const timeout = waitDeadline(options)
  if (pending === undefined) return Promise.resolve()
  const settled = pending.then(() => undefined, queueBindings().settleWait ? () => undefined : undefined)
  if (signal === undefined && timeout === undefined) return settled
  return waitForHost(settled, signal, timeout)
}
