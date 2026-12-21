import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import {
  anthropicMessagesProtocol,
  DEFAULT_MAX_TOKENS,
  serializeAnthropicRequest,
  translateAnthropicStream,
  type AnthropicDialect,
  type AnthropicSerializeOptions,
  type AnthropicTranslateOptions,
  type ProtocolRequest,
  type ProtocolSseEvent,
  type ProtocolStreamChunk,
} from '@alvin0/ai-agent-sdk-protocol-anthropic-messages'
import {
  geminiInteractionsProtocol,
  serializeGeminiInteractionsRequest,
  translateGeminiInteractionsStream,
  type GeminiInteractionsDialect,
} from '@alvin0/ai-agent-sdk-protocol-gemini-interactions'

interface ErrorShape {
  code: string
  message: string
  cause?: { name: string; message: string }
}
interface RequestCase<Dialect> {
  name: string
  requestJson: string
  dialect: Dialect
  wireJson?: string
  error?: ErrorShape
}
interface StreamCase<Controls> {
  name: string
  displayName: string
  frames: ProtocolSseEvent[]
  controls?: Controls
  chunksJson: string
  error?: ErrorShape
}

function fixtures<Dialect, Controls, DefaultDialect = Dialect>(slug: string) {
  return JSON.parse(readFileSync(new URL(`../fixtures/parity/${slug}/codec.json`, import.meta.url), 'utf8')) as {
    defaultDialect: DefaultDialect
    endpointPath: string
    headerCases?: { dialect: DefaultDialect; headers: Record<string, string> }[]
    serializeCases: RequestCase<Dialect>[]
    streamCases: StreamCase<Controls>[]
  }
}

function errorShape(value: unknown): ErrorShape | undefined {
  if (value === undefined) return undefined
  expect(value).toBeInstanceOf(ModelError)
  const { code, message, cause } = value as ModelError
  if (cause === undefined) return { code, message }
  expect(cause).toBeInstanceOf(Error)
  const { name, message: detail } = cause as Error
  return { code, message, cause: { name, message: detail } }
}

function replayRequests<Dialect>(
  cases: readonly RequestCase<Dialect>[], serialize: (request: ProtocolRequest, dialect: Dialect) => unknown,
) {
  it.each(cases)('serializes $name byte for byte', ({ requestJson, dialect, wireJson, error }) => {
    let actual: string | undefined
    let failure: unknown
    try {
      actual = JSON.stringify(serialize(JSON.parse(requestJson) as ProtocolRequest, dialect))
    } catch (caught) {
      failure = caught
    }
    expect(actual).toBe(wireJson)
    expect(errorShape(failure)).toEqual(error)
  })
}

function replayStreams<Controls>(
  cases: readonly StreamCase<Controls>[],
  translate: (
    events: AsyncIterable<ProtocolSseEvent>, displayName: string, controls?: Controls,
  ) => AsyncGenerator<ProtocolStreamChunk>,
) {
  it.each(cases)('translates $name', async ({ frames, displayName, controls, chunksJson, error }) => {
    async function* events() {
      for (const frame of frames) yield frame
    }
    const chunks: ProtocolStreamChunk[] = []
    let failure: unknown
    try {
      for await (const chunk of translate(events(), displayName, controls)) chunks.push(chunk)
    } catch (caught) {
      failure = caught
    }
    expect(JSON.stringify(chunks)).toBe(chunksJson)
    expect(errorShape(failure)).toEqual(error)
  })
}

describe('Anthropic Messages parity', () => {
  const archived = fixtures<AnthropicSerializeOptions, AnthropicTranslateOptions, AnthropicDialect>('anthropic-messages')
  it('uses the archived defaults, endpoint and headers', () => {
    expect(anthropicMessagesProtocol.defaultDialect).toEqual(archived.defaultDialect)
    expect(anthropicMessagesProtocol.endpointPath({} as ProtocolRequest, archived.defaultDialect)).toBe(archived.endpointPath)
    expect(anthropicMessagesProtocol.protocolHeaders?.(archived.defaultDialect)).toEqual({ 'anthropic-version': '2023-06-01' })
    for (const { dialect, headers } of archived.headerCases ?? []) {
      expect(anthropicMessagesProtocol.protocolHeaders?.(dialect)).toEqual(headers)
    }
    expect(DEFAULT_MAX_TOKENS).toBe(8192)
  })
  replayRequests(archived.serializeCases, serializeAnthropicRequest)
  replayStreams(archived.streamCases, translateAnthropicStream)
})

describe('Gemini Interactions parity', () => {
  const archived = fixtures<GeminiInteractionsDialect, ProtocolRequest>('gemini-interactions')
  it('uses the archived defaults and endpoint', () => {
    expect(geminiInteractionsProtocol.defaultDialect).toEqual(archived.defaultDialect)
    expect(geminiInteractionsProtocol.endpointPath()).toBe(archived.endpointPath)
  })
  replayRequests(archived.serializeCases, serializeGeminiInteractionsRequest)
  replayStreams(archived.streamCases, translateGeminiInteractionsStream)
})
