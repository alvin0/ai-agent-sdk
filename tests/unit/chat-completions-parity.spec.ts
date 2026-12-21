import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import * as chat from '../../packages/protocol-openai-chat-completions/src/index.ts'

interface ErrorShape {
  code: string
  message: string
  cause?: { name: string; message: string }
}

interface RequestCase {
  name: string
  requestJson: string
  dialect: chat.ChatCompletionsDialect
  wireJson?: string
  error?: ErrorShape
}

interface StreamCase {
  name: string
  frames: string[]
  options?: chat.ChatCompletionsTranslateOptions
  chunksJson: string
  nonFinite?: Record<string, string>
  error?: ErrorShape
}

interface HttpInput extends Omit<chat.ChatCompletionsHttpFailure, 'headers'> {
  headers: Record<string, string>
}

type ErrorCase =
  | { operation: 'classification'; args: [number, string]; value: string }
  | { operation: 'moderation'; args: [string]; value: boolean }
  | { operation: 'parse'; args: [string]; value: chat.ParsedChatCompletionsError }
  | { operation: 'http'; args: [HttpInput]; value: ErrorShape }
  | { operation: 'inline'; args: [chat.WireErrorBody | string, string]; value: ErrorShape }

const fixturePath = new URL('../fixtures/parity/openai-chat-completions/codec.json', import.meta.url)
const fixtures = JSON.parse(readFileSync(fixturePath, 'utf8')) as {
  defaultDialect: chat.ChatCompletionsDialect
  endpoint: string
  protocolHeaders?: Record<string, string>
  serializeCases: RequestCase[]
  streamCases: StreamCase[]
  errorCases: ErrorCase[]
}

function errorShape(error: unknown): ErrorShape | undefined {
  if (error === undefined) return undefined
  expect(error).toBeInstanceOf(ModelError)
  const { code, message, cause, failure } = error as ModelError
  if (cause !== undefined) expect(cause).toBeInstanceOf(Error)
  return JSON.parse(JSON.stringify({
    ...failure, code, message,
    cause: cause === undefined ? undefined : { name: (cause as Error).name, message: (cause as Error).message },
  })) as ErrorShape
}

it('uses the archived Chat Completions dialect and endpoint', () => {
  const protocol = chat.openAiChatCompletionsProtocol
  expect(protocol.defaultDialect).toEqual(fixtures.defaultDialect)
  expect(protocol.endpointPath({} as chat.ProtocolRequest, { ...fixtures.defaultDialect, path: '/deployment/chat' }))
    .toBe(fixtures.endpoint)
  expect(protocol.protocolHeaders?.(fixtures.defaultDialect)).toEqual(fixtures.protocolHeaders)
})

it.each(fixtures.serializeCases)('serializes $name byte for byte', ({ requestJson, dialect, wireJson, error }) => {
  let result: string | undefined
  let failure: unknown
  try {
    result = JSON.stringify(chat.serializeChatCompletionsRequest(JSON.parse(requestJson) as chat.ProtocolRequest, dialect))
  } catch (caught) {
    failure = caught
  }
  expect(result).toBe(wireJson)
  expect(errorShape(failure)).toEqual(error)
})

it.each(fixtures.streamCases)('translates $name', async ({ frames, options, chunksJson, nonFinite, error }) => {
  async function* events() {
    for (const data of frames) yield { event: 'unused', data }
  }
  const actual: chat.ProtocolStreamChunk[] = []
  let failure: unknown
  try {
    for await (const chunk of chat.translateChatCompletionsStream(events(), 'Fixture', options)) actual.push(chunk)
  } catch (caught) {
    failure = caught
  }
  expect(JSON.stringify(actual)).toBe(chunksJson)
  if (nonFinite !== undefined) {
    const usage = actual.find(chunk => chunk.type === 'usage')?.usage
    expect(Object.fromEntries(Object.entries(usage ?? {}).map(([key, value]) =>
      [key, typeof value === 'number' ? String(value) : undefined]))).toEqual(nonFinite)
  }
  expect(errorShape(failure)).toEqual(error)
})

function replayError(fixture: ErrorCase): unknown {
  switch (fixture.operation) {
    case 'classification': return chat.chatCompletionsErrorCode(...fixture.args)
    case 'moderation': return chat.isContentFilteredError(...fixture.args)
    case 'parse': return chat.parseChatCompletionsErrorBody(...fixture.args)
    case 'http': {
      const [failure] = fixture.args
      return errorShape(chat.chatCompletionsHttpError({ ...failure, headers: new Headers(failure.headers) }))
    }
    case 'inline': return errorShape(chat.chatCompletionsStreamError(...fixture.args))
  }
}

it.each(fixtures.errorCases)('replays archived $operation errors ($args)', fixture => {
  expect(JSON.parse(JSON.stringify(replayError(fixture)))).toEqual(fixture.value)
})
