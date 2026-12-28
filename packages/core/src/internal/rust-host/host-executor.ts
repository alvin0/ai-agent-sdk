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

export type EventHandoff = boolean | number | Promise<void> | { until?: string; turns: number }
type HandOff<T> = { batch: readonly T[]; controller: AbortController; defer: EventHandoff; reason: string }

/** The producer may fill the next slot once its last event has been taken. */
function eventSlot<T>() {
  let ready = deferred<HandOff<T> | undefined>()
  let ack = deferred<boolean>()
  let closed = false
  function advance(defer: boolean) {
    ready = deferred<HandOff<T> | undefined>()
    const previous = ack
    // Let the async generator deliver the event before waking the producer.
    const delivered = Promise.resolve().then(() => Promise.resolve())
    // A direct turn also lets an immediate return withdraw the acknowledgement.
    if (defer) void delivered.then(() => Promise.resolve()).then(() => previous.resolve(!closed))
    else void delivered.then(() => previous.resolve(true))
    ack = deferred<boolean>()
  }
  function emit(batch: readonly T[], controller: AbortController, defer: EventHandoff, reason: string) {
    if (closed) return Promise.resolve(false)
    ready.resolve({ batch, controller, defer, reason })
    return ack.promise
  }
  return {
    emit, advance, take: () => ready.promise,
    end() { ready.resolve(undefined) },
    fail(error: unknown) {
      if (closed) return
      void ready.promise.catch(() => undefined)
      ready.reject(error)
    },
    close() { closed = true; ack.resolve(false) },
  }
}

// Let the model producer make progress without blocking the reader on I/O.
async function handoff(turns: number) {
  for (let turn = 0; turn < turns; turn++) await undefined
}

// Once step-start reaches the consumer, slow streams can read ahead again.
async function forward(boundary: Exclude<EventHandoff, boolean>) {
  if (boundary instanceof Promise) return boundary
  await handoff(typeof boundary === "number" ? boundary : boundary.turns)
  if (typeof boundary === "object") delete boundary.until
}

function batches<T>(
  run: (emit: ReturnType<typeof eventSlot<T>>["emit"]) => Promise<void>): AsyncIterable<T> {
  return {
    async *[Symbol.asyncIterator]() {
      const slot = eventSlot<T>()
      const task = run(slot.emit)
      void task.then(slot.end, slot.fail)
      let current: HandOff<T> | undefined
      try {
        while ((current = await slot.take())) {
          let remaining = current.batch.length
          for (const event of current.batch) {
            if (--remaining === 0) slot.advance(current.defer === true)
            if (!remaining && typeof current.defer !== "boolean") await forward(current.defer)
            yield event
          }
        }
      } finally {
        slot.close()
        if (current) {
          // A numeric handoff has already yielded, even when its extra turn count was zero.
          if (current.defer === false) {
            await Promise.resolve().then(() => Promise.resolve()).then(() => Promise.resolve())
          }
          current.controller.abort(new Error(current.reason))
          await task
        }
      }
    },
  }
}

export function pullBatches<T>(
  run: (emit: ReturnType<typeof eventSlot<T>>["emit"]) => Promise<void>): AsyncIterable<T> {
  return {
    [Symbol.asyncIterator]() {
      const iterator = batches(run)[Symbol.asyncIterator]()
      let pending: Promise<IteratorResult<T>> | undefined
      function next() {
        const reading = iterator.next()
        pending = reading
        function done() { if (pending === reading) pending = undefined }
        void reading.then(done, done)
        return reading
      }
      // Node can destroy a Readable before its pending next() settles.
      async function interrupt(error: unknown) {
        if (pending) {
          await pending.catch(() => undefined)
          await handoff(1)
        }
        return iterator.throw!(error)
      }
      // Preserve generator call order during the handoff before iterator.throw().
      type Read = Promise<IteratorResult<T>>
      let closing: Read | undefined
      function enqueue(call: () => Read): Read {
        if (!closing) return call()
        closing = closing.then(call, call)
        return closing
      }
      return {
        next: () => enqueue(next),
        return: value => enqueue(() => iterator.return!(value)),
        throw(error) {
          closing = enqueue(() => interrupt(error))
          return closing
        },
      }
    },
  }
}
