import { executeHost } from "./run-host-executor.ts"
import type { ChildCapabilities, ChildEffect } from "./run-child.ts"
import type { ProgramBinding } from "./run-ports.ts"
import { loadedChild } from "./program-handles.ts"
import { waitTransitions, childRequest, childFailure } from "./program-authority.ts"
import type {
  NestedLoadResult, NestedToolDescriptor, NestedToolPort, NestedToolResult,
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
  const observeWait = waitTransitions(waiting => {
    capabilities.wait(waiting)
    for (const listener of waiters) listener(waiting)
  })

  capabilities.observe(observeWait)

  const generation: ChildHost["generation"] = name => {
    if (name === undefined) return {}
    try {
      const value = capabilities.sourceGeneration(name)
      return value === undefined ? {} : { generation: value }
    } catch (error) {
      return { authorityError: capabilities.rememberError(error) }
    }
  }

  const call: NestedToolPort["call"] = (name, args, options) => {
    try {
      const { input, stamp } = childRequest(name, args, options, generation, capabilities, publication)
      const initial = JSON.parse(binding.startProgramChild(id, input, stamp)) as Packet
      return executeHost({ kind: "child", packet: initial, id, binding, name, capabilities, publication, observeWait, generation })
    } catch (error) {
      return Promise.reject(error)
    }
  }

  return {
    catalog: () => catalog,
    call,
    load(handle) {
      const { generation: source, authorityError } = generation(capabilities.retained.get(handle))
      const result = JSON.parse(binding.loadProgramResult(id, JSON.stringify({
        handle, source, authorityError, at: Date.now(),
      }))) as NestedLoadResult
      return freezePacket(loadedChild(result, capabilities, authorityError))
    },
    release(handle) {
      const released = binding.releaseProgramResult(id, handle)
      if (released) capabilities.retained.delete(handle)
      return released
    },
    experimentalOnWait(listener) {
      waiters.add(listener)
      return () => { waiters.delete(listener) }
    },
  }
}

export function materializeChild(packet: ChildResult, { capabilities, name }: ChildHost): NestedToolResult {
  switch (packet.kind) {
    case "completed": {
      if (packet.retained !== undefined) capabilities.retained.set(packet.retained, name)
      return freezePacket(packet.result)
    }
    case "rejected": return Object.freeze({ ok: packet.ok, code: packet.code, message: packet.message })
    case "toolFailed": return childFailure(capabilities.error(packet.error))
    case "fatal": throw capabilities.error(packet.error)
  }
}
