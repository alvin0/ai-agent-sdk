import type { Publication } from "./run-commands.ts"

/** Fresh JSON packets are trees. Detached structured clones may also
 * contain aliases or cycles, with frozen nodes marking visited objects. */
export function freezePacket<T>(value: T, graph = false): T {
  const pending: object[] = [value as object]
  while (pending.length) {
    const node = pending.pop()! as Record<string, unknown>
    if (graph && Object.isFrozen(node)) continue
    Object.freeze(node)
    for (const key of Object.keys(node)) {
      const child = node[key]
      if (child !== null && typeof child === "object") pending.push(child)
    }
  }
  return value
}

export function parseFrozen<Value>(encoded: string): Value {
  return JSON.parse(encoded, (_key, value: unknown) => {
    return typeof value === "object" && value !== null ? Object.freeze(value) : value
  }) as Value
}

// JSON omits own undefined properties, including fields cleared by a reviewer.
type Fields = { undefinedFields?: string[][]; result: object }

function restore(result: object, path: string[]) {
  let node: unknown = result
  for (const key of path.slice(0, -1)) {
    if (!node || typeof node !== "object" || !Object.hasOwn(node, key)) return
    node = (node as Record<string, unknown>)[key]
  }
  if (!node || typeof node !== "object") return
  Object.defineProperty(node, path.at(-1)!, { value: undefined, writable: true, enumerable: true, configurable: true })
}

export function restoreFields(event: object) {
  const packet = event as Fields
  if (packet.undefinedFields === undefined) return
  for (const path of packet.undefinedFields) restore(packet.result, path)
  delete packet.undefinedFields
}

export function freezeHistoryPacket<T extends { event: object }>(input: T[] | { entries: T[] }) {
  for (const row of Array.isArray(input) ? input : input.entries) restoreFields(row.event)
  return freezePacket(input)
}

// The queue can append to a batch. Only its original single event is prepared.
const prepared = Symbol("prepared event")
type Prepared<T> = T[] & { [prepared]?: T }

function preparedEvent<T extends object>(event: T) {
  const batch: Prepared<T> = [event]
  batch[prepared] = Object.freeze(event)
  return batch
}

export function isPrepared<T>(batch: Prepared<T>) {
  return batch.length === 1 && batch[prepared] === batch[0]
}

// Rust asks for bytes and supplies the remaining idle delay.
const READ = "@"
// Rust issued a pull with an ordinal and a timeout, without a public event.
export const SILENT = ">"
// The pull header is followed by the complete first event of a template.
const BLOCK = "^"
// The same header is followed by verbatim text for the current template.
const TEXT = "+"
// Only the JS cursor adds this prefix to distinguish publications from legacy chunks.
export const PUBLISHED = "="

export function bodyResponse(packet: string) {
  return packet.startsWith(READ) ? Number(packet.slice(1)) : PUBLISHED + packet
}

type Delta = Extract<NonNullable<Publication["events"]>[number], { type: "text-delta" }>

export function turnDecoder(decodeFull: (packet: string) => Publication) {
  let block: Delta
  return (packet: string): Publication => {
    const first = packet[0]
    if (first === SILENT) {
      const end = packet.indexOf(",")
      const id = Number(packet.slice(1, end))
      return { step: { effects: [{ kind: "pull", id }] }, modelWaitMs: Number(packet.slice(end + 1)),
        dispatch: "capability" } as Publication
    }
    if (first !== TEXT && first !== BLOCK) return decodeFull(packet)
    const comma = packet.indexOf(",")
    const start = packet.indexOf("\n", comma)
    const id = Number(packet.slice(1, comma))
    const modelWaitMs = Number(packet.slice(comma + 1, start))
    const value = packet.slice(start + 1)
    if (first === BLOCK) [block] = JSON.parse(value) as [Delta]
    const event: Delta = first === BLOCK ? block : { type: block.type, index: block.index, text: value,
      phase: block.phase, trace: { ...block.trace } }
    Object.freeze(event.trace)
    return { step: { effects: [{ kind: "pull", id }] }, modelWaitMs, eventsReady: true,
      dispatch: "capability", events: preparedEvent(event) } as Publication
  }
}
