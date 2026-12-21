import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { ModelError, resolveRetryPolicy } from '@alvin0/ai-agent-sdk-core'
import { createRustHost, runRustTask } from '../../../packages/core/src/internal/rust-host/index.ts'
import { getRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'
import { resolvingBridge } from '../../../packages/provider-http/src/transport/bridge.ts'
import { transportJson } from '../../../packages/provider-http/src/transport/json.ts'

const fixture = new URL('../../fixtures/parity/js-glue/transport.json', import.meta.url)

it('replays the provider JSON transport and callback executor from the TypeScript recording', async () => {
  const requests: unknown[] = []
  const output: unknown[] = []
  const responses = [[200, '{"answer":42}'], [200, '{'], [429, '{"error":{"message":"retry"}}']] as const
  for (const [status, raw] of responses) {
    try {
      output.push(await transportJson({
        connection: {
          baseUrl: 'https://fixture.test', headers: { 'X-Test': 'fixture' }, retryPolicy: resolveRetryPolicy(undefined, 'fixture'),
          fetch: async (url, init) => {
            requests.push([url, init?.method, init?.headers, init?.body])
            return new Response(raw, { status, headers: { 'content-type': 'application/json', 'retry-after': '2' } })
          },
        },
        path: '/answer', accept: 'application/json', body: { value: { ask: true }, encoded: '{"ask":true}', bytes: 12 },
        displayName: 'Fixture', provider: 'fixture', model: 'fixture',
      }, (_session, body) => body))
    } catch (error) {
      if (!(error instanceof ModelError)) throw error
      output.push({ code: error.code, message: error.message, status: error.failure.status,
        retryAfter: error.failure.providerRetryAfterMs, cause: (error.cause as Error | undefined)?.name })
    }
  }
  const runtime = getRustRuntime()!
  const reason = { code: 'fixture', name: 'Thrown', message: 'original value' }
  const host = createRustHost({ callbacks: new Map([
    ['echo', (value: unknown) => value], ['fail', () => { throw reason }],
  ]) })
  const echo = await runRustTask(runtime.callHost('echo', '{"value":1}'), host)
  let original = false
  try {
    await runRustTask(runtime.callHost('fail', 'null'), host)
  } catch (error) {
    original = error === reason
  }
  const result = JSON.parse(JSON.stringify({ responses, requests, output, echo, original }))
  expect(result).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('retains callback error identity until asynchronous result decoding settles', async () => {
  const reason = Symbol('original callback value')
  const host = createRustHost({ callbacks: new Map([['throw', () => { throw reason }]]) })
  let errorHandle: unknown
  let freed = false
  const task = {
    poll() {
      return errorHandle === undefined
        ? '{"ops":[{"id":0,"kind":"call","payload":{"callback":"throw","value":null}}],"done":null}'
        : JSON.stringify({ ops: [], done: { Ok: errorHandle } })
    },
    requestBody: () => null,
    completeJson() {},
    completeBytes() {},
    fail(_id: number, json: string) { errorHandle = JSON.parse(json) },
    abort() {},
    free() { freed = true },
  }

  const decodeResult = async (value: unknown, resolve: (value: unknown) => unknown) => {
    await Promise.resolve()
    expect(freed).toBe(false)
    return resolve(value)
  }
  Object.defineProperty(decodeResult, 'call', { get() { throw new Error('unexpected property read') } })
  await expect(runRustTask(task, host, { opaqueErrors: true, decodeResult })).resolves.toBe(reason)
  expect(freed).toBe(true)
})

it('preserves JavaScript UTF-16 code units in the consumer stop reason', async () => {
  const displayName = 'Fixture\uD800'
  const bridge = resolvingBridge(undefined, displayName, () => { throw new Error('unexpected setup') })
  expect(bridge.taskOptions.consumerReturnReason).toHaveProperty('message', `${displayName} stream consumer stopped`)
  await bridge.close()
})
