import type { StreamChunk } from "../../../stream/index.ts"
import { readAdapterItem } from "../../../runtime/model-stream-host.ts"

export type ModelRead = {
  packetSource?: AsyncIterator<StreamChunk> | undefined
  record(value: unknown, kind?: string, terminal?: object): StreamChunk
}

export function adapterRead(iterator: AsyncIterator<StreamChunk>, source: AsyncIterator<StreamChunk>,
  slots: ModelRead, arrived: () => void) {
  let ended = false
  async function read(): Promise<IteratorResult<StreamChunk>> {
    if (ended) return iterator.next()
    try {
      const item = await readAdapterItem(source)
      arrived()
      ended = item.done || item.failed
      const value = item.done || item.failed
        ? slots.record(undefined, undefined, item) : slots.record(item.value, item.value.type)
      if (item.done) return iterator.next()
      return { done: false, value: await value }
    } catch (reason) {
      ended = true
      return iterator.throw!(reason)
    }
  }
  return read
}
