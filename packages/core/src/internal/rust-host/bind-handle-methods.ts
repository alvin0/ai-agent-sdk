// One host effect creates the private method table. Bound parameters keep the
// JS references visible to the collector and each call forwards a numeric slot.
export function bindHandleMethods(
  this: object, state: object,
  invoke: (api: object, state: object, slot: number, first?: unknown, second?: unknown) => unknown,
  names: string,
): object {
  const api: Record<string, unknown> = {}
  let slot = 0
  for (const name of names.split(',')) api[name] = invoke.bind(undefined, this, state, slot++)
  return api
}

/** Install Rust's private method slots once. Forward the live receiver on each call. */
export function installHandleMethods(
  prototype: object, names: string,
  invoke: (slot: number, receiver: object, args: unknown[]) => unknown,
): void {
  names.split(',').forEach((name, slot) => {
    Object.defineProperty(prototype, name, {
      configurable: true, writable: true,
      value(this: object, ...args: unknown[]) { return invoke(slot, this, args) },
    })
  })
}
