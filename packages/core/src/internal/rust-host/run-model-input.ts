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
export const inputHost = { joinMessages, freezePacket,
  copy: (source: object) => ({ ...source }),
  omitTools: ({ tools: _tools, ...rest }: Base) => rest,
  encodedSize: (encoder: TextEncoder, input: object) => encoder.encode(JSON.stringify(input)).byteLength,
}
type Base = Omit<GenerateOptions, "messages">
type Limit = Record<'bytes' | 'standard' | 'process' | 'finalAnswer' | 'forcedFinal', number>
type Width = { count: number; bytes: number }
type Sizes = { requestLimit?: Limit; programRequestWidth?: { withOneTool: Limit; bySlot: Width[]; fixed: Width } }

export function modelInput(base: Base,
  request: Request,
  tools?: GenerateOptions["tools"], forcedSystem?: string, trailingSchemas?: number) {
  return effectReceipt<GenerateOptions>("modelInput", { host: inputHost, base, request, tools, forcedSystem,
    trailingSchemas })
}
export function modelRequestLimit(bytes: number | undefined, base: Base, forcedSystem?: string) {
  return effectReceipt<Limit | undefined>("requestLimit", { host: inputHost, bytes, base, forcedSystem })
}
export function programRequestWidths(bytes: number | undefined, base: Base,
  schemas: readonly ModelToolSchema[], byName: readonly string[], forcedSystem?: string) {
  return effectReceipt<Sizes>("programWidths", { host: inputHost, bytes, base, schemas, byName, forcedSystem })
}
