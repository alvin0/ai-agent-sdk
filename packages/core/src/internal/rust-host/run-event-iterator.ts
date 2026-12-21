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

export function runEventIterator(port: DeliveryPort): AsyncIterableIterator<AgentRunEvent, unknown> {
  let batch: AgentRunEvent[] = []
  let index = 0
  port.observeBuffer?.(() => batch.length - index)
  let opened = false
  let closed = false
  let pending: Promise<unknown> | undefined

  function track(operation: Work): Promise<Item> {
    if (!(operation instanceof Promise)) return Promise.resolve(operation)
    pending = operation
    const release = () => { if (pending === operation) pending = undefined }
    void operation.then(release, release)
    return operation
  }

  function schedule(operation: () => Work): Promise<Item> {
    if (pending !== undefined) return track(pending.then(operation, operation))
    try {
      return track(operation())
    } catch (error) {
      return Promise.reject(error)
    }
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

  function fail(error: unknown): never | Promise<never> {
    const cleanup = close()
    if (cleanup !== undefined) return cleanup.then(() => { throw error })
    throw error
  }

  function pull(): Work {
    try {
      const item = next()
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
      if (pending === undefined && index < batch.length) {
        return Promise.resolve({ done: false, value: batch[index++]! })
      }
      return schedule(pull)
    },
    return(value?: unknown) {
      return schedule(() => {
        const item: Item = { done: true, value }
        const cleanup = close()
        return cleanup === undefined ? item : cleanup.then(() => item)
      })
    },
    throw(error?: unknown) { return schedule(() => fail(error)) },
  }
  return iterator
}
