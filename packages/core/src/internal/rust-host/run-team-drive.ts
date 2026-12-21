import { queueBindings } from "./run-team-setup-batch.ts"
import { agentPolicy } from "./agent-policy.ts"
import type { TeamEngine } from "./run-ports.ts"
import { performPublication, nextSessionCommand, type Waiting, type MemberPublication, type TerminalPublication, type SessionCommand } from "./run-host-executor.ts"
import type { SessionData, SessionTransport } from "./run-engine-session.ts"
import type { ToolScope } from "./run-worker-setup.ts"
import type { MemoryHost } from "./run-team-memory.ts"
import type { Command, Receipt, TeamReceipt } from "./run-team-wire.ts"
import { runStamp } from "./run-engine-effects.ts"

export type MemberEffectTransport = Pick<SessionTransport, "instructions"> & {
  drive(...args: Parameters<SessionTransport["drive"]>): Promise<TerminalPublication | undefined>
  readonly toolScope: ToolScope | undefined
  activate(generation: number): MemberEffectTransport
  data(): SessionData
}

export type Waiter = {
  command: Command
  resolve(publication: MemberPublication): void
  reject(error: unknown): void
  idle?(remaining: number | null): void
}

/** Bind Rust member ports to promises, abort listeners and live store callbacks. */
export function memberDrives(
  engine: TeamEngine,
  enqueue: (waiter: Waiter) => void,
  claimWait: (member: number, source: "timer" | "abort" | "interrupt", signal: AbortSignal) => "keep" | "timer" | "abort" | "interrupt",
  persistence: MemoryHost["persistence"],
  cancelMember?: (member: number, reason?: unknown) => Promise<void>,
) {
  const parked = new Map<number, Omit<Waiter, "command"> & { interrupt?(): void }>()

  function deliver(waiter: Omit<Waiter, "command">, publication: Receipt): void {
    if ("idle" in publication) {
      waiter.idle?.(publication.remaining)
      return
    }
    if ("code" in publication) {
      waiter.reject(Object.assign(new Error(publication.message), { code: publication.code }))
    } else {
      waiter.resolve(publication)
    }
  }

  function memberDrive(member: number): SessionTransport["drive"]
  function memberDrive(member: number, generation: number | undefined): MemberEffectTransport["drive"]
  function memberDrive(member: number, generation?: number): MemberEffectTransport["drive"] {
    return (input, effects, publish, events) => new Promise((resolve, reject) => {
      const acquired = events === undefined ? engine.acquireDrive(member) : engine.acquireStreamDrive(member, events)
      if (!acquired) return agentPolicy<never>("teamDriveBusy", null)
      let cleanup: (() => void) | undefined
      const fail = (error: unknown) => {
        cleanup?.()
        engine.releaseDrive(member)
        reject(error)
      }
      function submit(command: SessionCommand | Exclude<TeamReceipt, { kind: "redirectReceipt" }>, idle?: Waiter["idle"]) {
        enqueue({ command: generation === undefined ? { ...command, member } : { ...command, member, generation }, resolve: receive, reject: fail,
          ...(idle === undefined ? {} : { idle }),
        })
      }
      function park(value: MemberPublication, waiting: Waiting) {
        if (waiting.route === "persist") {
          persistence!.resume(waiting.memory!, waiting.effect, effects.signal, submit, fail)
          return
        }
        if (waiting.route === "cancel") {
          if (cancelMember === undefined) throw new Error(queueBindings().missing.cancel)
          const { cancellation, target } = waiting.cancellation!
          void cancelMember(target).then(() => submit({
            kind: "closeReceipt", input: { cancellation, stamp: runStamp() },
          }), fail)
          return
        }
        const signal = effects.signal
        let timer: ReturnType<typeof setTimeout> | undefined
        function resumeWait(source: "timer" | "abort" | "interrupt") {
          const action = claimWait(member, source, signal)
          if (action === "keep") return
          if (action === "timer") {
            submit({ kind: "waitTimer", input: { effect: waiting.effect, stamp: runStamp() } }, schedule)
            return
          }
          if (action === "interrupt") {
            if (timer !== undefined) clearTimeout(timer)
            submit({ kind: "waitTimer", input: { effect: waiting.effect, stamp: runStamp(), interrupted: true } }, schedule)
            return
          }
          const next = nextSessionCommand(value, effects)
          if (next instanceof Promise) void next.then(submit, fail)
          else submit(next)
        }
        const abort = () => resumeWait("abort")
        function schedule(remaining: number | null) {
          if (remaining === null) return
          timer = setTimeout(() => resumeWait("timer"), Math.ceil(remaining))
        }
        parked.set(member, { resolve: receive, reject: fail, interrupt: () => resumeWait("interrupt") })
        cleanup = () => {
          parked.delete(member)
          if (timer !== undefined) clearTimeout(timer)
          signal.removeEventListener("abort", abort)
          cleanup = undefined
        }
        if (signal.aborted) abort()
        else {
          signal.addEventListener("abort", abort, { once: true })
          schedule(waiting.delayMs)
        }
      }
      function receive(value: MemberPublication) {
        try {
          cleanup?.()
          if (value.settled) {
            engine.releaseDrive(member)
            return resolve(undefined)
          }
          const command = performPublication(value, effects, publish, park)
          if (command === undefined) return
          if ("response" in command) {
            engine.releaseDrive(member)
            resolve(command)
            return
          }
          if (command instanceof Promise) void command.then(submit, fail)
          else submit(command)
        } catch (error) {
          fail(error)
        }
      }
      if (persistence === undefined) submit({ kind: "start", input })
      else persistence.start({ kind: "start", input }, effects.signal, submit, fail)
    })
  }

  function memberTransport(
    member: number, instructions: string, toolScope?: ToolScope, generation?: number,
  ): MemberEffectTransport {
    return {
      instructions, toolScope, drive: memberDrive(member, generation),
      activate: next => memberTransport(member, instructions, toolScope, next),
      data: () => engine.member(member),
    }
  }

  function transport(member: number): SessionTransport {
    return { engine: engine.member(member), drive: memberDrive(member) }
  }

  return { parked, deliver, transport, memberTransport }
}
