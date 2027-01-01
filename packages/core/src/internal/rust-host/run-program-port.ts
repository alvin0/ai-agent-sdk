import { deliverChild } from "./run-child-delivery.ts"
import type { ChildCapabilities } from "./run-child.ts"
import type { ProgramBinding } from "./run-ports.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { snapshotJsonValue } from "../../primitives/json-snapshot.ts"
import type {
  NestedToolDescriptor, NestedToolPort,
} from "../../agent/tool/nested.ts"
import { freezePacket } from "./freeze-packet.ts"
export type { ToolFault, BodyReceipt as ToolOutcome } from "./run-protocol.ts"
import type { runObservationEffects } from "./run-observation-effects.ts"

export type Program = number & { readonly kind: "program" }
type Generation = { tool: number; generation: number }

export interface ProgramPublication {
  stamp(): { at: string; monotonicMs: number }
  observation?: Pick<ReturnType<typeof runObservationEffects>, "dispatch" | "forgetSpan"> | undefined
  notifyStream?: ((notification?: "hold") => void) | undefined
}

export type { ProgramBinding } from "./run-ports.ts"

export interface ProgramCapabilities extends ChildCapabilities {
  /** The live state of the attachment. The port reads why it is closed. */
  readonly state: { ended: boolean | undefined; execution: AbortSignal }
  wait(waiting: boolean): void
  observe(notify: (waiting: boolean) => void): void
  plainArguments(name: string, tool: number): boolean
  sourceGeneration(name: string): Generation | undefined
  error(id: number): unknown
  rememberError(error: unknown): number
  childFailure(id: number): { ok: false; code: string; message: string }
  retained: Map<string, string>
}

/** Drive a program's host capabilities while Rust owns authority and result retention. */
export function runProgramPort(
  binding: ProgramBinding,
  { id, descriptors }: { id: Program; descriptors: NestedToolDescriptor[] },
  capabilities: ProgramCapabilities, publication?: ProgramPublication,
): NestedToolPort {
  const catalog = freezePacket(descriptors)
  const waiters = new Set<(waiting: boolean) => void>()
  const state = {
    binding, id, capabilities, publication, freezePacket, snapshotJsonValue,
    parse, stringify, active: 0,
    plain: (request: string) => request.slice(0, -1) + ',"plainArguments":true}',
    startChild(name: string, request: string, clock?: string) {
      return deliverChild(state, name, JSON.parse(binding.startProgramChild(id, request, clock)))
    },
    notify(waiting: boolean) {
      capabilities.wait(waiting)
      for (const listener of waiters) listener(waiting)
    },
  }
  toolFlow("programOpen", state)
  return {
    catalog: () => catalog,
    call: (name, args, options) => toolFlow("programStart", state, name, { args, options }),
    load(handle) { return toolFlow("programLoad", state, handle) },
    release(handle) { return toolFlow("programRelease", state, handle) },
    experimentalOnWait(listener) {
      waiters.add(listener)
      return () => { waiters.delete(listener) }
    },
  }
}

const { parse, stringify } = JSON
