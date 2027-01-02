import type { GenerateOptions, ModelToolSchema } from "../../contract/index.ts"
import type { Message } from "../../message/index.ts"
import { sourcePackets } from "./encoded-run-history.ts"
import { freezePacket } from "./freeze-packet.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { ModelStage } from "./run-model-stages.ts"
export type { ModelStage } from "./run-model-stages.ts"

export const messageOwners = new WeakMap<object, object>()
const projections = new WeakMap<object, Message[]>()
type Request = { messages: Message[]; prefix?: number; head?: Message[]; stage?: ModelStage | undefined }

/** Put the new messages after the retained part of the last projection. The encoded source moves with them. */
function joinMessages(base: object, { head = [], prefix = 0, messages: suffix }: Request) {
  const owner = messageOwners.get(base) ?? base
  const tail = (projections.get(owner) ?? []).slice(0, prefix).concat(suffix)
  projections.set(owner, tail)
  const messages = Object.freeze(head.concat(tail))
  sourcePackets.set(messages, sourcePackets.get(suffix)!)
  return messages
}
type Base = Omit<GenerateOptions, "messages">
type Limit = Record<"bytes" | "standard" | "process" | "finalAnswer" | "forcedFinal", number>
type Width = { count: number; bytes: number }
type Sizes = { requestLimit?: Limit; programRequestWidth?: { withOneTool: Limit; bySlot: Width[]; fixed: Width } }
type Template = {
  name: string
  label: Exclude<keyof Limit, "bytes">
  text: boolean
  disable: boolean
  whenTools: boolean
  forced: string | null
}

let templates: Template[] | undefined
function stages() {
  return templates ??= JSON.parse(effectReceipt<string>("requestStages")) as Template[]
}

type Schemas = GenerateOptions["tools"]
export function inputSchemas(base: Base, tools: Schemas, trailing?: number | object): Schemas {
  if (tools === undefined) return
  const fixed = base.tools
  if (fixed === undefined) return tools
  if (typeof trailing === "object") return effectReceipt("leadSchemas", fixed, tools, trailing)
  if (!trailing) return fixed.concat(tools)
  return fixed.slice(0, -trailing).concat(tools, fixed.slice(-trailing))
}

type Input = { -readonly [P in keyof GenerateOptions]: GenerateOptions[P] }
function project(input: Input, plan: Template | undefined, forced?: string): GenerateOptions {
  if (!plan) return input
  if (plan.text) input.outputFormat = { type: "text" }
  if (plan.forced !== null) {
    input.system = forced ?? (input.system ? input.system.concat("\n\n", plan.forced) : plan.forced)
  }
  if (plan.disable || plan.whenTools && input.tools?.length) input.toolChoice = "none"
  return input
}

export function modelInput(base: Base, request: Request,
  tools?: Schemas, forcedSystem?: string, trailingSchemas?: number) {
  const schemas = inputSchemas(base, tools, trailingSchemas)
  const messages = joinMessages(base, freezePacket(request))
  const input = { ...base } as Input
  if (schemas !== undefined) input.tools = schemas
  input.messages = messages
  const stage = request.stage
  return project(input, stage === undefined ? undefined : stages().find(item => item.name === stage), forcedSystem)
}

let encoder: TextEncoder | undefined
let encoderHost: typeof TextEncoder | undefined
function cachedEncoder() {
  const host = TextEncoder
  if (host !== encoderHost) {
    encoder = new host()
    encoderHost = host
  }
  return encoder!
}

function measure(bytes: number, base: Base, forcedSystem?: string) {
  const codec = cachedEncoder()
  // Admission precedes attachment of the host's AbortSignal.
  const { signal: _signal, ...descriptor } = base
  const limit = { bytes } as Limit
  for (const plan of stages()) {
    const input = project({ ...descriptor, messages: [] }, plan, forcedSystem)
    limit[plan.label] = codec.encode(JSON.stringify(input)).byteLength
  }
  return limit
}

export function modelRequestLimit(bytes: number | undefined, base: Base, forcedSystem?: string) {
  return bytes === undefined ? undefined : measure(bytes, base, forcedSystem)
}

function blank() { return { count: 0, bytes: 0 } }

export function programRequestWidths(bytes: number | undefined, base: Base,
  schemas: readonly ModelToolSchema[], byName: readonly string[], forcedSystem?: string): Sizes {
  if (bytes === undefined) return {}
  const { tools: _tools, ...empty } = base
  const requestLimit = measure(bytes, empty, forcedSystem)
  const withOneTool = measure(bytes, { ...empty, tools: [{} as ModelToolSchema] }, forcedSystem)
  const lookup = new Map(byName.map((name, index) => [name, index]))
  const bySlot = byName.map(blank)
  const fixed = blank()
  const codec = cachedEncoder()
  for (const schema of schemas) {
    const index = lookup.get(schema.name)
    const row = index === undefined ? fixed : bySlot[index]!
    row.count++
    row.bytes += codec.encode(JSON.stringify(schema)).byteLength
  }
  return { requestLimit, programRequestWidth: { withOneTool, bySlot, fixed } }
}

export function counters(source: unknown) {
  if (source === undefined) return
  const row: Record<string, number | null> = {}
  if (source && typeof source === "object") {
    for (const key of ["inputTokens", "outputTokens", "totalTokens", "cacheReadTokens",
      "cacheWriteTokens", "reasoningTokens"]) {
      try {
        const value: unknown = Reflect.get(source, key)
        if (value !== undefined) row[key] = typeof value === "number" ? value : null
      } catch { row[key] = null }
    }
  }
  return row
}
