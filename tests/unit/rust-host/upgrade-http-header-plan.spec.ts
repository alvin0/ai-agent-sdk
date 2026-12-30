import { AgentSdkError } from '@alvin0/ai-agent-sdk-core'
import { expect, it } from 'vitest'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import { frames } from './upgrade-stream-pipeline-fixture'

function scenario() {
  const log: string[] = []
  let round = 0
  let protocol: Record<string, string> = {}
  function trace(key: string, data: Record<string, string>) {
    return new Proxy(data, {
      ownKeys(target) {
        log.push(key + '.keys')
        return Reflect.ownKeys(target)
      },
      getOwnPropertyDescriptor(target, name) {
        log.push(key + '.' + String(name))
        return Reflect.getOwnPropertyDescriptor(target, name)
      },
    })
  }
  const provider = createHttpProvider({
    displayName: 'Header test',
    baseUrl: 'https://example.test',
    protocol: { ...openAiResponsesProtocol, protocolHeaders() {
      log.push('protocol')
      return trace('protocol', protocol)
    } },
    headers() {
      log.push('route')
      return trace('route', { 'X-Route': String(++round) })
    },
    auth: { kind: 'dynamic', resolve() {
      log.push('auth')
      return { 'x-ROUTE': 'a' + round }
    } },
    fetch: async (_, init) => {
      const headers = new Headers(init?.headers)
      log.push(String(headers.get('x-route')), String(headers.get('x-wire')))
      return new Response(frames('responses').join(''), { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  async function read(headers: Record<string, string>) {
    protocol = headers
    for await (const item of provider.stream({ provider: 'custom', model: 'fixture', messages: [] })) {
      if (item.type === 'text-delta') log.push('text')
    }
  }
  return { read, log }
}

it('reads layers in order, validates each before the next, and checks ownership before credentials', async () => {
  const { log, read } = scenario()
  const outcome = async (headers: Record<string, string>) => {
    try { await read(headers) } catch (error) {
      const { code, message } = error as Error & { code?: string }
      log.push(String(error instanceof AgentSdkError), String(code), message)
    }
    return log.splice(0)
  }
  expect(await outcome({ 'X-Wire': '1' })).toEqual([
    'route', 'protocol', 'protocol.keys', 'protocol.X-Wire', 'route.keys', 'route.X-Route',
    'auth', 'a1', '1', 'text', 'text', 'text',
  ])
  expect(await outcome({ 'X-Wire': 'bad\n' })).toEqual([
    'route', 'protocol', 'protocol.keys', 'protocol.X-Wire', 'true', 'HTTP_HEADER_INVALID',
    'Header name or value is invalid',
  ])
  expect(await outcome({ Authorization: 'bad' })).toEqual([
    'route', 'protocol', 'protocol.keys', 'protocol.Authorization', 'route.keys', 'route.X-Route',
    'true', 'HTTP_HEADER_RESERVED', 'Credential headers must be supplied by auth',
  ])
  expect(await outcome({ 'x-wire': '4' })).toEqual([
    'route', 'protocol', 'protocol.keys', 'protocol.x-wire', 'route.keys', 'route.X-Route',
    'auth', 'a4', '4', 'text', 'text', 'text',
  ])
})
