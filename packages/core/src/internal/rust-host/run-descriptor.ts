/** The store contract only admits own data. Never invoke an application accessor. */
export function ownData(source: object, key: PropertyKey, optional = false): unknown {
  const descriptor = Object.getOwnPropertyDescriptor(source, key)
  if (optional && descriptor === undefined) return undefined
  if (!descriptor || !("value" in descriptor)) throw new TypeError("Invalid memory store result")
  return descriptor.value
}

export function boundedRows<T>(items: unknown, limit: number, capture: (value: unknown) => T): T[] {
  if (!Array.isArray(items)) throw new TypeError("Invalid memory snapshot")
  const amount = ownData(items, "length")
  if (typeof amount !== "number" || !Number.isSafeInteger(amount) || amount < 0 || amount > limit) {
    throw new TypeError("Invalid memory snapshot length")
  }
  const rows = []
  for (let i = 0; i < amount; i++) rows.push(capture(ownData(items, i)))
  return rows
}
