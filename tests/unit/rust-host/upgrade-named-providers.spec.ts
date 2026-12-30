import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createUserMessage } from '@alvin0/ai-agent-sdk-core'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { anthropicAdapter } from '@alvin0/ai-agent-sdk-provider-anthropic'
import { geminiAdapter } from '@alvin0/ai-agent-sdk-provider-gemini'
import { frames, protocols, type Protocol } from './upgrade-stream-pipeline-fixture'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'providers.json')
const id = 'gpt-6-luna'

function adapter(protocol: Protocol, custom: boolean, fetch: typeof globalThis.fetch) {
  const model = { id, name: 'Sample', contextWindow: 8192, defaultMaxTokens: 333 }
  const options = {
    apiKey: 'fixture', models: [model], defaultMaxTokens: 999, fetch,
    ...custom && { baseUrl: 'https://offline.invalid/edge/', headers: { 'X-Fixture': 'tag' } },
  }
  switch (protocol) {
    case 'responses': return openAiAdapter({ ...options,
      ...custom && { organization: 'org-test', project: 'proj-test', store: true } })
    case 'chat': return openAiAdapter({ ...options, api: 'chat-completions',
      ...custom && { compat: { maxTokensField: 'max_completion_tokens', streamUsage: false } } })
    case 'anthropic': return anthropicAdapter({ ...options,
      ...custom && { beta: ['one', 'two'], authHeader: 'bearer', promptCaching: true } })
    case 'gemini': return geminiAdapter({ ...options, ...custom && { store: true, authHeader: 'bearer' } })
  }
}

async function run(protocol: Protocol, custom: boolean) {
  const data = frames(protocol).join('')
  const sends: unknown[] = []
  const model = adapter(protocol, custom, async (url, init) => {
    const headers = Object.fromEntries(new Headers(init?.headers))
    sends.push({ url: String(url), headers, body: JSON.parse(String(init?.body)) })
    return new Response(data, { headers: { 'content-type': 'text/event-stream' } })
  })
  const provider = protocol === 'chat' || protocol === 'responses' ? 'openai' : protocol
  const catalog = await model.listModels(provider)
  const resolved = await model.resolveModel(provider, id)
  const call = await model.prepareCall(provider, id)
  const stream = call.stream({ provider, model: id, system: 'Test',
    messages: [createUserMessage({ source: { kind: 'user' }, content: [{ type: 'text', text: 'hello' }] })] })
  const events = []
  for await (const event of stream) events.push(event)
  return { protocol, custom, provider, catalog, resolved, sends, events, data }
}

it('records model metadata, provider defaults, dialect overrides, headers and stream events', async () => {
  const rows = []
  for (const protocol of protocols) {
    for (const custom of [false, true]) rows.push(await run(protocol, custom))
  }
  expect(rows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

async function refused(options: { baseUrl?: string, headers?: Record<string,string>, allowInsecureHttp?: boolean }) {
  let credentials = 0
  let sends = 0
  try {
    const adapter = openAiAdapter({
      ...options,
      async apiKey() { credentials++; return 'fixture' },
      async fetch() { sends++; return new Response('{}', { status: 401 }) },
    })
    const call = await adapter.prepareCall('openai', id)
    const stream = call.stream({ provider: 'openai', model: id, messages: [] })
    for await (const chunk of stream) {
      if (chunk.type === 'finish' && chunk.reason.kind === 'error') throw chunk.reason.failure
    }
    throw new Error('invalid request succeeded')
  } catch (error) {
    const { code, message } = error as { code?: string, message: string }
    return { code, message, credentials, sends }
  }
}

it('checks reserved header and base URL failures before sending', async () => {
  const failures = [
    await refused({ headers: { authorization: 'forbidden' } }),
    await refused({ baseUrl: 'https://offline.invalid/edge?test=1' }),
  ]
  expect(failures).toEqual([
    { code: 'HTTP_HEADER_RESERVED', credentials: 0, sends: 0, message: 'Credential headers must be supplied by auth' },
    { code: 'INVALID_REQUEST', credentials: 1, sends: 0,
      message: 'provider baseUrl must not contain a query or fragment' },
  ])
})

it.each(protocols)('surfaces concurrent 401s without replay for %s', async protocol => {
  const sends: string[] = []
  const model = adapter(protocol, false, async (_, init) => {
    const headers = new Headers(init?.headers)
    sends.push(headers.get('authorization') ?? headers.get('x-api-key') ?? headers.get('x-goog-api-key') ?? '')
    return new Response('{}', { status: 401 })
  })
  const provider = protocol === 'chat' || protocol === 'responses' ? 'openai' : protocol
  async function denied() {
    const call = await model.prepareCall(provider, id)
    const stream = call.stream({ provider, model: id, messages: [] })
    await expect(stream[Symbol.asyncIterator]().next()).rejects
      .toMatchObject({ failure: { code: 'AUTH', status: 401 } })
  }
  await Promise.all([denied(), denied()])
  const token = provider === 'openai' ? 'Bearer fixture' : 'fixture'
  expect(sends).toEqual([token, token])
})

it('requires an explicit opt-in to send to an internal HTTP gateway', async () => {
  const baseUrl = 'http://internal.invalid'
  const blocked = await refused({ baseUrl })
  expect(blocked).toEqual({
    code: 'INVALID_REQUEST', credentials: 1, sends: 0,
    message: 'provider baseUrl must use HTTPS unless allowInsecureHttp is explicitly enabled',
  })
  const admitted = await refused({ baseUrl, allowInsecureHttp: true })
  expect(admitted).toMatchObject({ code: 'AUTH', credentials: 1, sends: 1 })
})
