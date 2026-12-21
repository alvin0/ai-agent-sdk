// Capture the receiver with the method once. User values and thrown identities
// never pass through a native or wasm trampoline on subsequent invocations.
const apply = Reflect.apply
export function bindToolMethod(method: (...args: never[]) => unknown, receiver: object) {
  return (...args: unknown[]) => apply(method, receiver, args)
}

// Rust adds only immutable definitions that passed all capture checks.
export const captured = new WeakSet<object>()
