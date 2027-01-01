import { queueBindings } from "./run-team-setup-batch.ts"
import { steeringScope, controlWaitScope } from "./run-team-scopes.ts"
import { deadlineTimer } from "./run-abort-scope.ts"
import { waitForHost } from "./run-host-wait.ts"
import { waitDeadline } from "./run-team-limits.ts"
import { sessionBinding } from "./session-bindings.ts"
import type { Wait, ControlWake } from "./run-team-grants.ts"

type Target = number | string
type Options = { timeoutMs?: number; signal?: AbortSignal }
type Handle = Promise<unknown> | undefined
type Local = { worker: { name: string }; pending?: Promise<unknown> }
type State = {
  ensureSetup(id: number): Promise<unknown>
  capabilities: ReadonlyMap<number, Local>
  deliveries?: Set<Promise<unknown>>
  linked?: { whenIdle(name: string, signal: AbortSignal): Handle }
}
type WhenIdle = (name: string, signal: AbortSignal) => Promise<void>
const ignore = () => {}

function waitEffect(pending: Handle, options?: Options, schedule?: typeof deadlineTimer) {
  const signal = options?.signal
  try { signal?.throwIfAborted() }
  catch (error) {
    void pending?.then(ignore, ignore)
    throw error
  }
  const timeout = waitDeadline(options)
  if (pending === undefined) return Promise.resolve()
  const settled = pending.then(ignore, queueBindings().settleWait ? ignore : undefined)
  if (signal === undefined && timeout === undefined) return settled
  return waitForHost(settled, signal, timeout, undefined, false, schedule)
}

function setups(state: State, ids: number[], signal: AbortSignal) {
  const tasks = ids.map(id => state.ensureSetup(id))
  const delivering = tasks.length === 0 && Boolean(state.deliveries?.size)
  const plan = sessionBinding<{ kind: "setups" | "delivery" | "complete" }>({
    operation: { setups: { pending: tasks.length, delivering } },
  })
  switch (plan.kind) {
    case "delivery": return waitEffect(Promise.race(state.deliveries!), { signal })
    case "setups": return waitEffect(Promise.allSettled(tasks), { signal })
    case "complete": return waitEffect(undefined, { signal })
  }
}

async function deadlineWait(work: Handle, signal: AbortSignal, delay: number): Promise<void | ControlWake> {
  signal.throwIfAborted()
  const scope = controlWaitScope(signal, delay)
  try {
    await waitEffect(work, { signal: scope.signal })
  } catch (error) {
    const deadline = { expired: scope.deadline.aborted, cancelled: signal.aborted,
      own: scope.deadline.reason === error }
    const plan = sessionBinding<{ kind: "throw" | "timedOut" }>({ operation: { deadline } })
    if (plan.kind === "throw") throw error
    return plan.kind
  } finally { scope.dispose() }
}

function handles(state: State, ids: readonly Target[], signal: AbortSignal, whenIdle?: WhenIdle) {
  if (whenIdle !== undefined) {
    const names = ids.map(id => typeof id === "string" ? id : state.capabilities.get(id)?.worker.name)
    return names.map(name => name === undefined ? undefined : () => whenIdle(name, signal))
  }
  const tasks = ids.map(id => typeof id === "string"
    ? state.linked!.whenIdle(id, signal) : state.capabilities.get(id)?.pending)
  return tasks.map(task => task === undefined ? undefined : () => task.then(ignore, ignore))
}

function select(state: State, whenIdle?: WhenIdle): Wait {
  return async (ids, timing, signal) => {
    const calls = handles(state, ids, signal, whenIdle)
    const wait = { timing, available: calls.map(call => call !== undefined) }
    const plan = sessionBinding<{ indices: number[]; delay: number | null }>({ operation: { wait } })
    const items = plan.indices.map(index => calls[index]!())
    const work = items.length ? Promise.race(items) : undefined
    if (plan.delay === null) return waitEffect(work, { signal })
    return deadlineWait(work, signal, plan.delay)
  }
}

function interruption(steer: AbortSignal, signal: AbortSignal, failure?: { error: unknown }) {
  const interrupt = { interrupted: steer.aborted, aborted: signal.aborted, threw: !!failure,
    own: failure !== undefined && failure.error === steer.reason }
  const plan = sessionBinding<{ kind: "throw" | "interrupted" | "complete" }>({ operation: { interrupt } })
  if (plan.kind === "throw") throw failure!.error
  if (plan.kind === "interrupted") return plan.kind
  return undefined
}

async function interruptible(steer: AbortSignal, wait: Wait, [ids, timing, signal]: Parameters<Wait>) {
  const scope = steeringScope(signal, steer)
  let wake: void | ControlWake
  try {
    wake = await wait(ids, timing, scope.signal)
  } catch (error) {
    wake = interruption(steer, signal, { error })
  } finally { scope.dispose() }
  return interruption(steer, signal) ?? wake
}

export function controlWaits(state: State) {
  let controller = new AbortController()
  return {
    steer() {
      const previous = controller
      controller = new AbortController()
      previous.abort(new Error(queueBindings().steering))
    },
    interruptibleWait: (wait: Wait): Wait => (...args) => interruptible(controller.signal, wait, args),
    waitForSetups: (ids: number[], signal: AbortSignal) => setups(state, ids, signal),
    publicWaitMember: (whenIdle: WhenIdle) => select(state, whenIdle),
    waitForLocalEffect: select(state),
  }
}

export const waitHost = {
  waitForHost, waitDeadline, waitEffect, controlWaits,
  waitClose: (pending: Handle, options: Options) => waitEffect(pending, options, deadlineTimer),
}
