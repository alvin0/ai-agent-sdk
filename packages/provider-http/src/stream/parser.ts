import { absentEventName, carry, dataLengthOffset, header, eventHeaderBytes, packetHeaderBytes } from './packet.ts'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import { operation } from '../transport/operation.ts'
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
  const runtime = requireProviderHttpRuntime() as ReturnType<typeof requireProviderHttpRuntime> & {
    SseDecoder?: DecoderFactory; sseChunk?: Feed }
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
    throw parserError({ code: 'HTTP_SSE_LIMIT_EXCEEDED',
      message: packetText.decode(packet.subarray(packetHeaderBytes)) })
  }
  if (status !== 0) throw new TypeError('Invalid Rust SSE packet status')
}

interface Selection {
  feed?: Feed
  packets?: boolean
  started?: boolean
}

interface Reading {
  onActivity: (() => void) | undefined
  teardownTimeoutMs: number
  limits: SseParserLimits | undefined
}

/** Send the bytes to a protocol that translates them itself. */
function feedDecoder(feed: Feed, limits: SseParserLimits | undefined): SseDecoder {
  let settings = JSON.stringify(limits) ?? '{}'
  const send = (bytes: Uint8Array, done: boolean) => {
    const packet = feed(bytes, done ? '!' + settings : settings)
    settings = ''
    return packet
  }
  return { push: bytes => send(bytes, false), finish: () => send(new Uint8Array(), true) }
}

type Item = SseEvent | Uint8Array | string
interface Output { count: number; item(index: number): Item }

/** Read the events of a packet in order, each one when the consumer asks for it. */
function eventReader(packet: Uint8Array, view: DataView, count: number): Output {
  const text = packetText.decode(packet.subarray(packetHeaderBytes + count * eventHeaderBytes))
  let offset = 0
  return { count, item(index) {
    const start = packetHeaderBytes + index * eventHeaderBytes
    const nameLength = view.getUint32(start, true)
    const dataLength = view.getUint32(start + dataLengthOffset, true)
    const event = nameLength === absentEventName ? undefined : text.slice(offset, offset += nameLength)
    const data = text.slice(offset, offset += dataLength)
    return { event, data }
  } }
}

const nothing: Output = { count: 0, item: () => '' }

function openPacket(packet: Uint8Array, view: DataView, count: number, selection: Selection): Output {
  if (!count) return nothing
  if (selection.feed) return { count: 1, item: () => packetText.decode(packet.subarray(packetHeaderBytes)) }
  return selection.packets ? { count: 1, item: () => packet } : eventReader(packet, view, count)
}

const selectDecoder = (selection: Selection, limits: SseParserLimits | undefined) =>
  selection.feed ? feedDecoder(selection.feed, limits) : openDecoder(limits)

type Read = Awaited<ReturnType<ReadableStreamDefaultReader<Uint8Array>['read']>>
const release = (decoder: SseDecoder | undefined) => decoder?.free?.()
const heard = (onActivity: Reading['onActivity'], comments: number) => onActivity === undefined ? 0 : comments
const hasBytes = (read: Read) => !read.done && read.value?.byteLength
const decode = (decoder: SseDecoder, read: Read) =>
  read.done ? decoder.finish() : decoder.push(read.value ?? new Uint8Array())

async function* packetStream(stream: ReadableStream<Uint8Array>, { onActivity, teardownTimeoutMs, limits }: Reading,
  selection: Selection): AsyncGenerator<Item> {
  const reader = stream.getReader()
  let decoder: SseDecoder | undefined
  let drained = false
  let failed = false
  try {
    selection.started = true
    decoder = selectDecoder(selection, limits)
    while (!drained) {
      const read = await reader.read()
      if (onActivity !== undefined && hasBytes(read)) await onActivity()
      const packet = decode(decoder, read)
      const view = new DataView(packet.buffer, packet.byteOffset, packet.byteLength)
      const { status, count, comments } = header(view)
      for (let i = heard(onActivity, comments); i > 0; i--) await onActivity!()
      checkPacket(packet, status)
      const output = openPacket(packet, view, count, selection)
      for (let i = 0; i < output.count; i++) yield output.item(i)
      drained = read.done
    }
  } catch (error) {
    failed = true
    throw error
  } finally {
    try {
      release(decoder)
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
  const iterator = packetStream(stream, { onActivity, teardownTimeoutMs, limits }, selection)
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
