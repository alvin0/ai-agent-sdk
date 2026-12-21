import { performWire } from "./host-executor.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type {
  ContextSection, ContextSectionScope, ContextSectionState, ContextToolTouch,
} from "../../agent/context/types.ts"
import { deepFreeze } from "../../primitives/index.ts"

export interface ContextSectionRequest {
  section: number
  step: number
  current: ContextSectionState | null
  adoptionText?: string
  maxTextBytes: number
  touches: ContextToolTouch[]
}

export type ContextSectionReply = { kind: "set"; state: ContextSectionState } | { kind: "retract" | "unchanged" }

export function contextRegistrations(sections: readonly ContextSection[] | undefined) {
  return sections?.map(({ id, retractionText }) => ({ id, retractionText }))
}

/** Run exactly the callback requested by the engine. The next section can see its committed row. */
export function resolveContextSection(
  sections: readonly ContextSection[] | undefined,
  scope: ContextSectionScope | undefined,
  request: ContextSectionRequest,
  signal: AbortSignal,
): ContextSectionReply | Promise<ContextSectionReply> {
  return effectReceipt("resolveSection", request, scope, signal, deepFreeze, sections?.[request.section], performWire)
}
