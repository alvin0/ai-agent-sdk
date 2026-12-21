import { absentEventName, carry, dataLengthOffset, header, eventHeaderBytes, packetHeaderBytes } from './packet.ts'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import { operation } from '../common/operation.ts'
import { requireProviderHttpRuntime } from '../transport/bridge.ts'
import type { SseEvent } from './sse.ts'
import type { SseParserLimits } from './config.ts'

interface SseDecoder {
  push(bytes: Uint8Array): Uint8Array
  finish(): Uint8Array
  free?(): void
}

type DecoderFactory = new (limits: string) => SseDecoder

const dataPackets = Symbol.for("@alvin0/ai-agent-sdk.provider-sse-data-packets.v1")
const translatedPackets = Symbol.for('@alvin0/ai-agent-sdk.provider-sse-translated.v1')
type Feed = (bytes: Uint8Array, limits: string) => Uint8Array
const packetText = new TextDecoder('utf-8', { ignoreBOM: true })

function parserError(error: unknown): Error {
  return requireProviderHttpRuntime().glue('c1sStreamFault', [error, true], { ModelError }) as Error
}

function openDecoder(limits: SseParserLimits | undefined): SseDecoder {
  const runtime = requireProviderHttpRuntime() as ReturnType<typeof requireProviderHttpRuntime> & { SseDecoder?: DecoderFactory; sseChunk?: Feed }
  if (typeof runtime.SseDecoder !== 'function') {
    throw new ModelError('The provider-http package requires the core Rust runtime with an SSE decoder', 'TRANSPORT')
  }
  const Decoder = runtime.SseDecoder
  const read = runtime.sseChunk
  let state = JSON.stringify(limits) ?? '{}'
  if (!read) return new Decoder(state)
  let owned: SseDecoder | undefined
  let resume = false
  let eof: Uint8Array | undefined
  return {
    push(bytes) {
      if (resume) return (owned ??= new Decoder(state)).push(bytes)
      const packet = carry(read(bytes, state))
      resume = packet.stateFlag
      state = packetText.decode(packet.state)
      eof = packet.fault
      return packet.rest
    },
    finish() {
      if (owned) return owned.finish()
      if (eof) throw parserError({ code: 'HTTP_SSE_LIMIT_EXCEEDED', message: packetText.decode(eof) })
      return new Uint8Array(packetHeaderBytes)
    },
    free() { owned?.free?.() },
  }
}

function checkPacket(packet: Uint8Array, status: number): void {
  if (status === 1) {
    throw parserError({ code: 'HTTP_SSE_LIMIT_EXCEEDED', message: packetText.decode(packet.subarray(packetHeaderBytes)) })
  }
  if (status !== 0) throw new TypeError('Invalid Rust SSE packet status')
}

interface Selection {
  feed?: Feed
  packets?: boolean
  started?: boolean
}

async function* packetStream(
  stream: ReadableStream<Uint8Array>, onActivity: (() => void) | undefined,
  teardownTimeoutMs: number, limits: SseParserLimits | undefined, selection: Selection,
): AsyncGenerator<SseEvent | Uint8Array | string> {
  const reader = stream.getReader()
  let decoder: SseDecoder | undefined
  let drained = false
  let failed = false
  try {
    selection.started = true
    const feed = selection.feed
    if (feed) {
      let settings = JSON.stringify(limits) ?? '{}'
      const send = (bytes: Uint8Array, done: boolean) => {
        const packet = feed(bytes, done ? '!' + settings : settings)
        settings = ''
        return packet
      }
      decoder = { push: bytes => send(bytes, false), finish: () => send(new Uint8Array(), true) }
    } else decoder = openDecoder(limits)
    for (;;) {
      const item = await reader.read()
      if (onActivity !== undefined && !item.done && item.value?.byteLength) await onActivity()
      const packet = item.done ? decoder.finish() : decoder.push(item.value ?? new Uint8Array())
      const view = new DataView(packet.buffer, packet.byteOffset, packet.byteLength)
      const { status, count, comments } = header(view)
      if (onActivity !== undefined) {
        for (let i = 0; i < comments; i++) await onActivity()
      }
      checkPacket(packet, status)
      if (count && feed) {
        yield packetText.decode(packet.subarray(packetHeaderBytes))
      } else if (count && selection.packets) {
        yield packet
      } else if (count) {
        const text = packetText.decode(packet.subarray(packetHeaderBytes + count * eventHeaderBytes))
        let offset = 0
        for (let i = 0; i < count; i++) {
          const start = packetHeaderBytes + i * eventHeaderBytes
          const nameLength = view.getUint32(start, true)
          const dataLength = view.getUint32(start + dataLengthOffset, true)
          const event = nameLength === absentEventName ? undefined : text.slice(offset, offset += nameLength)
          const data = text.slice(offset, offset += dataLength)
          yield { event, data }
        }
      }
      if (item.done) {
        drained = true
        return
      }
    }
  } catch (error) {
    failed = true
    throw error
  } finally {
    try {
      decoder?.free?.()
      if (!drained) await operation('cancelSse', { cancel: () => reader.cancel() },
        { rehydrateError: parserError }, { timeout: teardownTimeoutMs })
    } catch (error) {
      if (!failed) throw error
    } finally {
      reader.releaseLock()
    }
  }
}

export function parseSseBounded(
  stream: ReadableStream<Uint8Array>, onActivity: (() => void) | undefined,
  teardownTimeoutMs: number, limits?: SseParserLimits,
): AsyncGenerator<SseEvent> {
  // Select the iterator's representation before the first read. A partially
  // consumed event iterator must keep yielding the rest of its current chunk.
  const selection: Selection = {}
  const iterator = packetStream(stream, onActivity, teardownTimeoutMs, limits, selection)
  Object.defineProperty(iterator, dataPackets, {
    value() {
      if (selection.started || selection.feed || selection.packets) return undefined
      selection.packets = true
      return iterator
    },
  })
  Object.defineProperty(iterator, translatedPackets, {
    value(feed: Feed) {
      if (selection.started || selection.feed || selection.packets) return undefined
      selection.feed = feed
      return iterator
    },
  })
  return iterator as AsyncGenerator<SseEvent>
}
