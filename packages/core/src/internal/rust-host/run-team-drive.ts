import { agentPolicy } from "./agent-policy.ts"
import type { SessionAbort } from "./run-commands.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { executionHost } from "./run-engine-tools.ts"
import type { TeamEngine } from "./run-ports.ts"
import { performPublication, type Waiting, type MemberPublication, type TerminalPublication,
  type SessionCommand } from "./run-host-executor.ts"
import type { SessionData, SessionTransport } from "./run-engine-session.ts"
import type { ToolScope } from "./run-worker-setup.ts"
import type { MemoryHost } from "./run-team-memory.ts"
import type { Command, Receipt, TeamReceipt } from "./run-team-wire.ts"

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

type Parked = Omit<Waiter, "command"> & { interrupt?(): void }
type Ports = {
  engine: TeamEngine
  state: { enqueue(waiter: Waiter): void }
  parkDrive: (...args: unknown[]) => void
  persistence: MemoryHost["persistence"]
}
type Address = { member: number; generation?: number | undefined }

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

function startDrive({ engine, state, parkDrive, persistence }: Ports, address: Address,
  [input, effects, publish, events]: Parameters<SessionTransport["drive"]>) {
  const { member, generation } = address
  return new Promise<TerminalPublication | undefined>((resolve, reject) => {
    const acquired = events === undefined ? engine.acquireDrive(member) : engine.acquireStreamDrive(member, events)
    if (!acquired) return agentPolicy<never>("teamDriveBusy", null)
    let cleanup: (() => void) | undefined
    const abort = (input: SessionAbort) => submit({ kind: "abort", input })
    const host = { effects, failed: undefined, session: { abort } }
    // The engine ends the run of a broken exchange. A second failure ends the drive.
    const fail = (error: unknown) => {
      cleanup?.()
      try {
        effectReceipt("recoverSession", host, error, executionHost)
      } catch (cause) {
        engine.releaseDrive(member)
        reject(cause)
      }
    }
    function submit(command: SessionCommand | Exclude<TeamReceipt, { kind: "redirectReceipt" }>,
      idle?: Waiter["idle"]) {
      state.enqueue({ command: generation === undefined ? { ...command, member } : { ...command, member, generation },
        resolve: receive, reject: fail,
        ...(idle === undefined ? {} : { idle }),
      })
    }
    function park(value: MemberPublication, waiting: Waiting) {
      parkDrive({ member, value, waiting, effects, submit, fail, receive,
        install(dispose: () => void) { cleanup = () => { dispose(); cleanup = undefined } },
      })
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

/** Bind Rust member ports to promises, abort listeners and live store callbacks. */
export function memberDrives(
  engine: TeamEngine, state: Ports["state"], parkDrive: Ports["parkDrive"], persistence: Ports["persistence"],
) {
  const ports: Ports = { engine, state, parkDrive, persistence }
  const memberDrive = (member: number, generation?: number): MemberEffectTransport["drive"] =>
    (...input) => startDrive(ports, { member, generation }, input)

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
    return { engine: engine.member(member), drive: memberDrive(member) as SessionTransport["drive"] }
  }

  return { parked: new Map<number, Parked>(), deliver, transport, memberTransport }
}
