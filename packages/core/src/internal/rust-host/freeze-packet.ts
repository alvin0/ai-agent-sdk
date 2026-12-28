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
