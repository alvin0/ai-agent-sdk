import { readFileSync } from 'node:fs'
import { expect, it, vi } from 'vitest'
import { ModelError } from '@alvin0/ai-agent-sdk-core'
import { AgentSdkError } from '@alvin0/ai-agent-sdk-core/provider'
import { captureHeaderLayer, isSensitiveHeaderName, mergeHeaderLayers } from '../../../packages/provider-http/src/transport/header-layers.ts'
import { mergeRequestBody } from '../../../packages/provider-http/src/common/body-merge.ts'
import { appendQuery } from '../../../packages/provider-http/src/common/request-path.ts'
import { snapshotJsonObject } from '../../../packages/provider-http/src/common/json-snapshot.ts'
import { normalizeHttpBoundaryError } from '../../../packages/provider-http/src/common/failure.ts'
import { authSchemeResolved, credential, unionByName } from '../../../packages/provider-http/src/configurable/auth.ts'
import { boundedCatalog } from '../../../packages/provider-http/src/configurable/configuration-support.ts'
import { snapshotConfiguration } from '../../../packages/provider-http/src/configurable/configuration-snapshot.ts'
import { createRuntimeHttpProvider } from '../../../packages/provider-http/src/configurable/runtime-provider.ts'
import { catalogModelInfo, resolvedCatalogModelInfo } from '../../../packages/provider-http/src/base/transport.ts'
import { embeddingCatalogModelInfo, resolvedEmbeddingCatalogModelInfo } from '../../../packages/provider-http/src/transport/embedding-connection.ts'
import { resolveTransportLimits } from '../../../packages/provider-http/src/transport/limits.ts'
import { safeProviderFailure, redactHeaders, redactQueryUrl } from '../../../packages/provider-http/src/transport/http.ts'
import { parseSse } from '../../../packages/provider-http/src/stream/sse.ts'
import { parseSseBounded } from '../../../packages/provider-http/src/stream/parser.ts'
import { credentialLoginId, withCredentialRefresh } from '../../../packages/provider-http/src/transport/credential-refresh.ts'
import { defineWireProtocol } from '../../../packages/provider-http/src/protocol/definition.ts'

it('rehydrates a standalone parser limit failure and releases the original reader', async () => {
  const body = new Response('data: large\n\n').body!
  const parser = parseSseBounded(body, undefined, 100, { maxEvents: 1, maxEventChars: 3 })
  const next = parser.next()
  await expect(next).rejects.toBeInstanceOf(ModelError)
  await expect(next).rejects.toMatchObject({ code: 'HTTP_SSE_LIMIT_EXCEEDED' })
  expect(body.locked).toBe(false)
})

it('reports standalone parser cancellation timeout as a plain Error', async () => {
  vi.useFakeTimers()
  try {
    const body = new ReadableStream<Uint8Array>({
      start(controller) { controller.enqueue(new TextEncoder().encode('data: first\n\n')) },
      cancel() { return new Promise(() => undefined) },
    })
    const parser = parseSse(body, undefined, 5)
    expect(await parser.next()).toMatchObject({ value: { data: 'first' } })
    const closing = parser.return(undefined)
    const assertion = expect(closing).rejects.toThrow('SSE body ignored cancellation for more than 5ms')
    await vi.advanceTimersByTimeAsync(5)
    await assertion
    await expect(closing).rejects.not.toBeInstanceOf(ModelError)
    expect(body.locked).toBe(false)
  } finally {
    vi.useRealTimers()
  }
})

interface Fixture {
  readonly operation: string
  readonly input: unknown
  readonly output?: unknown
  readonly error?: { type: string; message: string; code?: string }
}

function fixtures(name: string): Fixture[] {
  return JSON.parse(readFileSync(new URL('../../fixtures/parity/provider-http/' + name + '.json', import.meta.url), 'utf8'))
}

const operations: Record<string, (...args: never[]) => unknown> = {
  mergeHeaders: mergeHeaderLayers, captureHeaders: captureHeaderLayer, sensitiveName: isSensitiveHeaderName,
  mergeBody: mergeRequestBody, appendQuery, transportLimits: resolveTransportLimits, snapshotJson: snapshotJsonObject,
  unionAuth: unionByName, failure: (value, message) => normalizeHttpBoundaryError(value, message).failure,
  embedding: embeddingCatalogModelInfo, resolvedEmbedding: resolvedEmbeddingCatalogModelInfo,
  configuration: snapshotConfiguration, catalogModel: catalogModelInfo, resolvedModel: resolvedCatalogModelInfo,
  boundedCatalog, safeFailure: safeProviderFailure, redactHeaders, redactQuery: redactQueryUrl,
}

function portable(value: unknown): unknown {
  return JSON.parse(JSON.stringify(value))
}

function compare(fixture: Fixture, actual: unknown, error?: unknown) {
  if (fixture.error !== undefined) {
    expect(error).toBeInstanceOf(Error)
    const failure = error as Error & { code?: string }
    expect(portable({ type: failure instanceof AgentSdkError ? 'AgentSdkError' : failure.name, message: failure.message, code: failure.code })).toEqual(fixture.error)
  } else {
    if (error !== undefined) throw error
    expect(portable(actual)).toEqual(fixture.output)
  }
}

it.each(fixtures('policy'))('replays the TypeScript $operation policy', fixture => {
  let actual: unknown
  let error: unknown
  try { actual = operations[fixture.operation]!(...fixture.input as never[]) } catch (cause) { error = cause }
  compare(fixture, actual, error)
})

const noContext = { signal: undefined, context: undefined }
const host = { displayName: 'Fixture' }

async function run(fixture: Fixture) {
  switch (fixture.operation) {
    case 'authScheme': return authSchemeResolved(host, fixture.input as never, 'fixture', noContext)
    case 'credential': return credential(fixture.input as string, 'Fixture', 'the fixture option', noContext)
    case 'loginId': {
      const [existing, token] = fixture.input as [string | null, string]
      return credentialLoginId(existing ?? undefined, token)
    }
    case 'standaloneSse': {
      const stream = new ReadableStream<Uint8Array>({
        start(controller) {
          for (const chunk of fixture.input as string[]) controller.enqueue(new TextEncoder().encode(chunk))
          controller.close()
        },
      })
      const events = []
      let activities = 0
      for await (const event of parseSse(stream, () => { activities++ })) events.push(event)
      return { events, activities }
    }
    case 'refresh': {
      const [first, second] = fixture.input as [string, string]
      const values: string[] = []
      const { signal } = new AbortController()
      await Promise.all([
        withCredentialRefresh('fixture', signal, async () => {
          values.push(first + ':start')
          await Promise.resolve()
          values.push(first + ':end')
        }),
        withCredentialRefresh('fixture', signal, async () => {
          values.push(second + ':start')
          values.push(second + ':end')
        }),
      ])
      return values
    }
    case 'runtime': return createRuntimeHttpProvider({
      displayName: 'Fixture', baseUrl: 'https://fixture.test', auth: { kind: 'none' },
      protocol: defineWireProtocol({
        id: 'fixture', defaultDialect: {}, endpointPath: () => '/generate', serialize: () => ({}),
        async *translate() {},
      }),
      ...fixture.input as object,
    }).providerInfo('fixture')
    default: throw new Error('Unknown fixture operation')
  }
}

it.each(fixtures('host-policy'))('replays the TypeScript $operation host behavior', async fixture => {
  let actual: unknown
  let error: unknown
  try { actual = await run(fixture) } catch (cause) { error = cause }
  compare(fixture, actual, error)
})
