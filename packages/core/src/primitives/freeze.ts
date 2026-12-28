type Frame = { node: object; keys: string[]; next: number }

function enter(node: unknown, seen: WeakSet<object>, stack: Frame[]) {
  if (node === null || typeof node !== "object" || node instanceof AbortSignal || seen.has(node)) return
  seen.add(node)
  Object.freeze(node)
  const keys = Object.keys(node)
  if (keys.length) stack.push({ node, keys, next: 0 })
}

/** Freeze enumerable children in property order. Read one at a time because
 * a getter may inspect the previous child. Live abort signals must stay writable. */
export function deepFreeze<T>(value: T): T {
  const seen = new WeakSet<object>()
  const stack: Frame[] = []
  enter(value, seen, stack)
  while (stack.length) {
    const frame = stack[stack.length - 1]!
    const key = frame.keys[frame.next++]!
    if (frame.next === frame.keys.length) stack.pop()
    enter(Reflect.get(frame.node, key), seen, stack)
  }
  return value
}
