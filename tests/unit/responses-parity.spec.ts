import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import {
  openAiResponsesProtocol,
  serializeResponsesRequest,
  translateResponsesStream,
  type ProtocolRequest,
  type ProtocolStreamChunk,
  type ResponsesDialect,
} from '@alvin0/ai-agent-sdk-protocol-responses'

interface ErrorShape { code: string; message: string; cause?: { name: string; message: string } }
interface RequestCase {
  name: string
  request: ProtocolRequest
  dialect: ResponsesDialect
  wireJson?: string
  error?: ErrorShape
}
interface StreamCase {
  name: string
  frames: string[]
  request?: ProtocolRequest
  chunks: ProtocolStreamChunk[]
  error?: ErrorShape
}

const fixtures = JSON.parse(readFileSync(new URL('../fixtures/parity/responses/codec.json', import.meta.url), 'utf8')) as {
  defaultDialect: ResponsesDialect
  serializeCases: RequestCase[]
  streamCases: StreamCase[]
}

function errorShape(error: unknown) {
  if (error === undefined) return undefined
  expect(error).toBeInstanceOf(ModelError)
  const { code, message, cause } = error as ModelError
  if (cause === undefined) return { code, message }
  expect(cause).toBeInstanceOf(Error)
  const { name, message: detail } = cause as Error
  return { code, message, cause: { name, message: detail } }
}

it('uses the archived Responses dialect and endpoint', () => {
  expect(openAiResponsesProtocol.defaultDialect).toEqual(fixtures.defaultDialect)
  expect(Object.isFrozen(openAiResponsesProtocol.defaultDialect.include)).toBe(true)
  expect(openAiResponsesProtocol.endpointPath({} as ProtocolRequest, fixtures.defaultDialect)).toBe('/responses')
  expect(openAiResponsesProtocol.protocolHeaders).toBeUndefined()
})

it.each(fixtures.serializeCases)('serializes $name byte for byte', ({ request, dialect, wireJson, error }) => {
  let result: string | undefined
  let failure: unknown
  try { result = JSON.stringify(serializeResponsesRequest(request, dialect)) } catch (caught) { failure = caught }
  expect(result).toBe(wireJson)
  expect(errorShape(failure)).toEqual(error)
})

it.each(fixtures.streamCases)('translates $name', async ({ frames, request, chunks, error }) => {
  async function* events() {
    for (const data of frames) yield { event: 'unused-event-name', data }
  }

  const actual: ProtocolStreamChunk[] = []
  let failure: unknown
  try {
    for await (const chunk of translateResponsesStream(events(), 'Fixture', request)) actual.push(chunk)
  } catch (caught) {
    failure = caught
  }
  expect(JSON.stringify(actual)).toBe(JSON.stringify(chunks))
  expect(errorShape(failure)).toEqual(error)
})
