import type { GenerateOptions, ModelToolSchema } from "../../contract/index.ts"
import type { Message } from "../../message/index.ts"
import { sourcePackets } from "./encoded-run-history.ts"
import { freezePacket } from "./freeze-packet.ts"

import { type ModelStage, stageInput, stageWidths } from "./run-model-stages.ts"
export type { ModelStage } from "./run-model-stages.ts"

export const messageOwners = new WeakMap<object, object>()
const projections = new WeakMap<object, Message[]>()

export function modelInput(
  base: Omit<GenerateOptions, "messages">,
  request: { messages: Message[]; prefix?: number; head?: Message[]; stage?: ModelStage | undefined },
  tools?: GenerateOptions["tools"],
  forcedSystem?: string,
  trailingSchemas = 0,
): GenerateOptions {
  // Team controls follow application tools and precede mode and provider schemas.
  const schemas = tools === undefined || base.tools === undefined ? tools
    : trailingSchemas === 0 ? base.tools.concat(tools)
    : base.tools.slice(0, -trailingSchemas).concat(tools, base.tools.slice(-trailingSchemas))
  const { head = [], prefix = 0, messages: suffix } = freezePacket(request)
  const owner = messageOwners.get(base) ?? base
  const tail = (projections.get(owner) ?? []).slice(0, prefix).concat(suffix)
  projections.set(owner, tail)
  const messages = Object.freeze(head.concat(tail))
  sourcePackets.set(messages, sourcePackets.get(suffix))
  const input = { ...base, ...(schemas === undefined ? {} : { tools: schemas }), messages }
  return stageInput(input, request.stage, forcedSystem)
}

// A TextEncoder carries no stream state. Keep it for the lifetime of its
// host constructor, including the per-stage size probes for program tools.
let encoding: { host: typeof TextEncoder; encoder: TextEncoder } | undefined
function requestEncoder() {
  const host = TextEncoder
  if (encoding?.host !== host) encoding = { host, encoder: new host() }
  return encoding.encoder
}

export function modelRequestLimit(
  bytes: number | undefined, base: Omit<GenerateOptions, "messages">, forcedSystem?: string,
) {
  if (bytes === undefined) return undefined
  const encoder = requestEncoder()
  const size = (stage?: ModelStage) => encoder.encode(JSON.stringify(
    stageInput({ ...base, messages: [] }, stage, forcedSystem),
  )).byteLength
  return stageWidths(bytes, size)
}

/** Capture schema widths before Rust applies a program's visibility grants. */
export function programRequestWidths(
  bytes: number | undefined, base: Omit<GenerateOptions, "messages">,
  schemas: readonly ModelToolSchema[], byName: readonly string[], forcedSystem?: string,
) {
  if (bytes === undefined) return {}
  const { tools: _tools, ...empty } = base
  const requestLimit = modelRequestLimit(bytes, empty, forcedSystem)
  const withOneTool = modelRequestLimit(bytes, { ...empty, tools: [{} as ModelToolSchema] }, forcedSystem)
  const slots = new Map(byName.map((name, slot) => [name, slot]))
  const bySlot = byName.map(() => ({ count: 0, bytes: 0 }))
  const fixed = { count: 0, bytes: 0 }
  const encoder = requestEncoder()
  for (const schema of schemas) {
    const slot = slots.get(schema.name)
    const width = slot === undefined ? fixed : bySlot[slot]!
    width.count++
    width.bytes += encoder.encode(JSON.stringify(schema)).byteLength
  }
  return { requestLimit, programRequestWidth: { withOneTool, bySlot, fixed } }
}
