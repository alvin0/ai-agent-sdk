import type { RunEffects, SessionCommand } from "./run-commands.ts"
import { nextSessionCommand, type MemberPublication, type Waiting } from "./run-host-executor.ts"
import type { Waiter } from "./run-team-drive.ts"
import type { MemoryHost } from "./run-team-memory.ts"
import type { TeamReceipt } from "./run-team-wire.ts"
import { runStamp } from "./run-engine-effects.ts"
import { queueBindings } from "./run-team-setup-batch.ts"
import { sessionBinding } from "./session-bindings.ts"

export type Parked = Omit<Waiter, "command"> & { interrupt(): void }
export type Cancel = (member: number, reason?: unknown, closing?: boolean) => Promise<void>

export interface Park {
  member: number
  waiting: Waiting
  effects: RunEffects
  value: MemberPublication
  receive(value: MemberPublication): void
  submit(command: SessionCommand | Exclude<TeamReceipt, { kind: "redirectReceipt" }>, idle?: Waiter["idle"]): void
  fail(error: unknown): void
  install(cleanup: () => void): void
}

interface State {
  parked: Map<number, Parked>
  queue: { pending: Map<number, Waiter> }
  cancel: Cancel | undefined
  persistence: MemoryHost["persistence"]
}

type Source = "abort" | "interrupt" | "timer"

function clock({ parked, queue }: State, frame: Park) {
  const { member, waiting, effects, submit, receive, fail, value } = frame
  const { signal } = effects
  let timer: ReturnType<typeof setTimeout> | undefined

  function schedule(delay: number | null) {
    if (delay !== null) timer = setTimeout(() => resume("timer"), Math.ceil(delay))
  }
  function resume(source: Source) {
    const claim = { source, aborted: signal.aborted, pending: queue.pending.get(member)?.command.kind }
    const action = sessionBinding<Source | "keep">({ drive: { claim } })
    if (action === "keep") return
    queue.pending.delete(member)
    if (action === "abort") {
      const next = nextSessionCommand(value, effects)
      if (next instanceof Promise) void next.then(submit, fail)
      else submit(next)
      return
    }
    if (action === "interrupt" && timer !== undefined) clearTimeout(timer)
    const input = { effect: waiting.effect, stamp: runStamp(),
      ...action === "interrupt" && { interrupted: true as const } }
    submit({ kind: "waitTimer", input }, schedule)
  }
  const abort = () => resume("abort")
  parked.set(member, { resolve: receive, reject: fail, interrupt: () => resume("interrupt") })
  frame.install(() => {
    parked.delete(member)
    if (timer !== undefined) clearTimeout(timer)
    signal.removeEventListener("abort", abort)
  })
  if (signal.aborted) return abort()
  signal.addEventListener("abort", abort, { once: true })
  schedule(waiting.delayMs)
}

function cancellation(cancel: Cancel | undefined, { waiting, submit, fail }: Park) {
  if (!cancel) throw new Error(queueBindings().missing.cancel)
  function report(cancellation: number) {
    return () => submit({ kind: "closeReceipt", input: { cancellation, stamp: runStamp() } })
  }
  if (waiting.route === "cancel") {
    const { cancellation, target } = waiting.cancellation!
    void cancel(target, undefined, true).then(report(cancellation), fail)
  } else {
    const { cancellation, targets } = waiting.dismissal!
    void Promise.allSettled(targets.map(member => cancel(member))).then(report(cancellation), fail)
  }
}

export function parkDrive(state: State, frame: Park) {
  const { waiting, effects, submit, fail } = frame
  switch (waiting.route) {
    case "cancel": case "dismiss": return cancellation(state.cancel, frame)
    case "persist": return state.persistence!.resume(waiting.memory!, waiting.effect, effects.signal, submit, fail)
    case "listen": return clock(state, frame)
  }
}
