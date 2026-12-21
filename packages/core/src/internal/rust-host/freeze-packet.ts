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
