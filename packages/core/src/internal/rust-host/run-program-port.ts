import { executeHost } from "./run-host-executor.ts"
import type { ChildCapabilities, ChildEffect } from "./run-child.ts"
import type { ProgramBinding } from "./run-ports.ts"
import { toolFlow } from "./tool-host-contract.ts"
import { reflection } from "../../primitives/json-check.ts"
import { errorCodeOf, messageOf } from "../../errors/thrown-value.ts"
import type {
  NestedToolDescriptor, NestedToolPort, NestedToolResult,
} from "../../agent/tool/nested.ts"
import { freezePacket } from "./freeze-packet.ts"
export type { ToolFault, BodyReceipt as ToolOutcome } from "./run-protocol.ts"
import type { ObservationAction, runObservationEffects } from "./run-observation-effects.ts"

type Id<Kind extends string> = number & { readonly kind: Kind }
export type Program = Id<"program">
type Generation = { tool: number; generation: number }

type Rejected = { ok: false; kind: "rejected"; code: string; message: string }
type Step = { kind: "step"; step: { child: Id<"child">; ticket: Id<"ticket">; effect: ChildEffect } }
export type ChildResult = Rejected | { kind: "completed"; retained?: string; result: NestedToolResult } | { kind: "fatal" | "toolFailed"; error: number }
type Observing = { kind: "observe"; observations: ObservationAction[]; forgetSpans?: number[] }
type Observed = { kind: "observed"; output: Step | ChildResult; forgetSpans: number[] }
type Output = Step | ChildResult | Observing | Observed
type Issued = Output | { kind: "streamed"; output: Output }
type Packet = Issued | { kind: "retireAround"; output: Issued }
export interface ChildHost {
  kind: "child"
  packet: Packet
  name: string
  id: Program
  binding: ProgramBinding
  capabilities: ProgramCapabilities
  publication: ProgramPublication | undefined
  observeWait(waiting: boolean): void
  generation(name: string | undefined): { generation?: Generation; authorityError?: number }
}

export interface ProgramPublication {
  stamp(): { at: string; monotonicMs: number }
  observation?: Pick<ReturnType<typeof runObservationEffects>, "dispatch" | "forgetSpan"> | undefined
  notifyStream?: (() => void) | undefined
}

export type { ProgramBinding } from "./run-ports.ts"

export interface ProgramCapabilities extends ChildCapabilities {
  wait(waiting: boolean): void
  observe(notify: (waiting: boolean) => void): void
  plainArguments(name: string, tool: number): boolean
  releaseAround(): void
  sourceGeneration(name: string): Generation | undefined
  error(id: number): unknown
  rememberError(error: unknown): number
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
    binding, id, capabilities, publication, freezePacket, reflection,
    parse, stringify, active: 0,
    observeWait: undefined as ChildHost["observeWait"] | undefined,
    generation: undefined as ChildHost["generation"] | undefined,
    plain: (request: string) => request.slice(0, -1) + ',"plainArguments":true}',
    startChild(name: string, request: string, clock?: string) {
      const packet = JSON.parse(binding.startProgramChild(id, request, clock)) as Packet
      // programOpen installs these before the port escapes.
      return executeHost({ kind: "child", packet, id, binding, name, capabilities, publication,
        observeWait: state.observeWait!, generation: state.generation! })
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
const helpers = { errorCodeOf, messageOf, freezePacket }
export function materializeChild(packet: ChildResult, host: ChildHost): NestedToolResult {
  return toolFlow("programResult", host, packet, helpers)
}
