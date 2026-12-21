import { deferred } from "./executor.ts"
export function callUser<A extends unknown[], T>(k: (...args: A) => T, receiver: unknown, ...args: A): T {
  return Reflect.apply(k, receiver, args)
}
export function resumeHost<T, R>(value: T | Promise<T>, next: (value: T) => R): R | Promise<Awaited<R>> {
  return value instanceof Promise ? value.then(next) as Promise<Awaited<R>> : next(value)
}

export function trackHost<T>(active: Set<Promise<T>> | undefined, task: Promise<T>) {
  if (!active) return
  active.add(task)
  const release = () => active.delete(task)
  void task.then(release, release)
}

/** Rust chooses a capability in a closed, invocation-local table. Never use
 * caller-supplied names as keys. Keep the ticket in the enclosing packet. */
export type WireAction<K extends PropertyKey = string, A extends readonly unknown[] = readonly unknown[], V = unknown> =
  | { op: "callUser"; key: K; args: A; watch?: boolean }
  | { op: "fetch" | "emit" | "build"; key: K; args: A }
  | { op: "await" | "throw"; key: K }
  | { op: "finish"; value: V }

export type WireReply<K, T> = { key: K; value: T }

/** No promise adoption on the synchronous path. The capability table is the
 * receiver unless a method has already been bound to its original receiver. */
export function performWire<T = unknown>(action: WireAction<PropertyKey>, ports: object): T {
  if (action.op === "finish") return action.value as T
  const port: unknown = Reflect.get(ports, action.key)
  switch (action.op) {
    case "throw": throw port
    case "await": return Promise.resolve(port) as T
    case "build": return Reflect.construct(port as new (...args: unknown[]) => T, action.args)
    default: return Reflect.apply(port as (...args: unknown[]) => T, ports, action.args)
  }
}

/** For owners that resume by ticket. An undefined value is omitted on JSON
 * wires. Raw values, including undefined, are preserved until projection. */
export function replyWire<K extends PropertyKey, T = unknown>(
  action: Exclude<WireAction<K>, { op: "finish" }>, ports: object, observe?: (pending: boolean) => void,
): WireReply<K, T> | Promise<WireReply<K, T>> {
  const value = performWire<T | Promise<T>>(action, ports)
  const reply = (value: T) => ({ key: action.key, value })
  if (value instanceof Promise && action.op === "callUser" && action.watch) {
    observe!(true)
    return value.finally(() => observe!(false)).then(reply)
  }
  return resumeHost(value, reply)
}

/** A producer may resume only after the consumer has advanced past its
 * last yield. Return acknowledges abandonment. Throw preserves the reason. */
export function pullBatches<T>(run: (emit: (batch: readonly T[]) => Promise<boolean>) => Promise<void>): AsyncIterable<T> {
  return {
    async *[Symbol.asyncIterator]() {
      let ready = deferred<readonly T[] | undefined>()
      let ack = deferred<boolean>()
      const task = run(batch => {
        ready.resolve(batch)
        return ack.promise
      })
      void task.then(() => ready.resolve(undefined), error => ready.reject(error))
      for (;;) {
        const batch = await ready.promise
        if (!batch) return
        let complete = false
        try {
          for (const event of batch) yield event
          complete = true
        } catch (error) {
          ack.reject(error)
          throw error
        } finally {
          if (!complete) {
            ack.resolve(false)
            await task
          }
        }
        ready = deferred<readonly T[] | undefined>()
        ack.resolve(true)
        ack = deferred<boolean>()
      }
    },
  }
}
export function joinHost<K, T, R>(keys: Iterable<K>, take: (key: K) => T | Promise<T>,
  publish: (key: K, result: T) => void | Promise<void>, finish: () => R): R | Promise<R> {
  const iterator = keys[Symbol.iterator]()
  function advance(): R | Promise<R> {
    for (let item = iterator.next(); !item.done; item = iterator.next()) {
      const key = item.value
      const pending = resumeHost(take(key), value => publish(key, value))
      if (pending) return pending.then(advance)
    }
    return finish()
  }
  return advance()
}
