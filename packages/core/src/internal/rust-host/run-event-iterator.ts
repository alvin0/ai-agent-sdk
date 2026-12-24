import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"

type Item = IteratorResult<AgentRunEvent, unknown>
type Work = Item | Promise<Item>

interface DeliveryPort {
  observeBuffer?(remaining: () => number): void
  read(): string | AgentRunEvent[]
  wait(): Promise<void>
  finish(): Promise<void>
  stop(): Promise<void>
}

const end = (): Item => ({ done: true } as Item)

/** Run one operation at a time, in the order of the calls. */
function serialWork() {
  const queue = { pending: undefined as Promise<unknown> | undefined, schedule }
  function track(operation: Work): Promise<Item> {
    if (!(operation instanceof Promise)) return Promise.resolve(operation)
    queue.pending = operation
    const release = () => { if (queue.pending === operation) queue.pending = undefined }
    void operation.then(release, release)
    return operation
  }
  function schedule(operation: () => Work): Promise<Item> {
    if (queue.pending !== undefined) return track(queue.pending.then(operation, operation))
    try {
      return track(operation())
    } catch (error) {
      return Promise.reject(error)
    }
  }
  return queue
}

/** The events of a port, batch by batch. */
function eventReader(port: DeliveryPort) {
  const reader = { buffered, next, close }
  let batch: AgentRunEvent[] = []
  let index = 0
  let opened = false
  let closed = false
  port.observeBuffer?.(() => batch.length - index)
  function buffered(): AgentRunEvent | undefined {
    return index < batch.length ? batch[index++]! : undefined
  }
  function next(): Work {
    if (closed) return end()
    opened = true
    const event = batch[index]
    if (event !== undefined) {
      index++
      return { done: false, value: event }
    }
    const packet = port.read()
    if (packet.length === 0) return port.wait().then(next)
    if (packet === "null") {
      closed = true
      return port.finish().then(end)
    }
    batch = typeof packet === "string" ? JSON.parse(packet) as AgentRunEvent[] : packet
    index = 0
    return next()
  }
  function close(): Promise<void> | undefined {
    if (closed) return undefined
    closed = true
    batch = []
    return opened ? port.stop() : undefined
  }
  return reader
}

export function runEventIterator(port: DeliveryPort): AsyncIterableIterator<AgentRunEvent, unknown> {
  const reader = eventReader(port)
  const work = serialWork()

  function fail(error: unknown): never | Promise<never> {
    const cleanup = reader.close()
    if (cleanup !== undefined) return cleanup.then(() => { throw error })
    throw error
  }

  function pull(): Work {
    try {
      const item = reader.next()
      return item instanceof Promise ? item.catch(fail) : item
    } catch (error) {
      return fail(error)
    }
  }

  const iterator: AsyncIterableIterator<AgentRunEvent, unknown> = {
    [Symbol.asyncIterator]() { return iterator },
    next() {
      // Buffered events need no scheduling closure. Never overtake a
      // pending read, return or throw, even after a batch becomes visible.
      const value = work.pending === undefined ? reader.buffered() : undefined
      return value === undefined ? work.schedule(pull) : Promise.resolve({ done: false, value })
    },
    return(value?: unknown) {
      return work.schedule(() => {
        const item: Item = { done: true, value }
        const cleanup = reader.close()
        return cleanup === undefined ? item : cleanup.then(() => item)
      })
    },
    throw(error?: unknown) { return work.schedule(() => fail(error)) },
  }
  return iterator
}
