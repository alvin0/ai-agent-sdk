import { expect, it, vi } from 'vitest'
import { ModelAdapter, ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { openAiChatCompletionsProtocol } from '../../../packages/protocol-openai-chat-completions/src/protocol.ts'
import { createHttpProvider } from '../../../packages/provider-http/src/configurable/http-provider.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

const bodySerializer = Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body')
const historyReader = Symbol.for('@alvin0/ai-agent-sdk/read-encoded-run-history')
type Serialize = typeof openAiChatCompletionsProtocol.serialize

function offlineFetch() {
  const stream = [
    'data: {"choices":[{"index":0,"delta":{"content":"Checked."},"finish_reason":null}]}',
    'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}',
    'data: [DONE]',
  ].join('\n\n') + '\n\n'
  return vi.fn<typeof globalThis.fetch>(async () =>
    new Response(stream, { headers: { 'content-type': 'text/event-stream' } }))
}

it('sends a growing Rust session transcript with a prepared history packet', async () => {
  const raw = Object.getOwnPropertyDescriptor(openAiChatCompletionsProtocol.serialize, bodySerializer)?.value as
    (request: Parameters<Serialize>[0], dialect: Parameters<Serialize>[1]) => string
  const read = Object.getOwnPropertyDescriptor(ModelAdapter, historyReader)?.value as
    (messages: Parameters<Serialize>[0]['options']['messages']) => string | undefined
  const packetLengths: number[] = []
  const expected: string[] = []
  const serialize = Object.defineProperty(vi.fn((...args: Parameters<typeof openAiChatCompletionsProtocol.serialize>) => openAiChatCompletionsProtocol.serialize(...args)), bodySerializer, {
    value(request: Parameters<Serialize>[0], dialect: Parameters<Serialize>[1]): string {
      const messages = request.options.messages
      const history = read(messages)
      expect(history).toBeDefined()
      expect(JSON.parse(history!)).toEqual(messages)
      expect(read([...messages])).toBeUndefined()
      packetLengths.push(messages.length)
      expected.push(JSON.stringify(openAiChatCompletionsProtocol.serialize(
        { ...request, options: { ...request.options, messages: [...messages] } }, dialect,
      )))
      const stringify = vi.spyOn(JSON, 'stringify')
      try {
        const body = raw(request, dialect)
        const fullTranscriptEncodes = stringify.mock.calls.filter(([value]) =>
          (value as { options?: { messages?: unknown } } | null | undefined)?.options?.messages === messages,
        )
        expect(fullTranscriptEncodes).toHaveLength(0)
        return body
      } finally {
        stringify.mockRestore()
      }
    },
  })
  const fetch = offlineFetch()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], createHttpProvider({
    displayName: 'Fixture',
    protocol: { ...openAiChatCompletionsProtocol, serialize },
    baseUrl: 'https://fixture.invalid',
    auth: { kind: 'none' },
    models: [{ id: 'gpt-6-luna' }],
    fetch,
  }))
  const session = defineAgent({
    id: 'prepared-http-history', provider: 'offline', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Check the local fixture.', compaction: false, memory: { autoCaptureObjective: false },
  }).createSession({ registry })
  try {
    expect((await session.run('Read é and 🧪.')).text).toBe('Checked.')
    expect((await session.run('Read the revised fixture.')).text).toBe('Checked.')
    expect(packetLengths).toEqual([1, 3])
    expect(serialize).not.toHaveBeenCalled()
    expect(fetch.mock.calls.map(([, init]) => init?.body)).toEqual(expected)
  } finally {
    await session.close()
  }
})

it('retains the prepared transcript for a plugin-installed mixed OpenAI route', async () => {
  const runtime = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & {
    AgentSessionEngine: { prototype: { start(input: string): string } }
  }
  const start = vi.spyOn(runtime.AgentSessionEngine.prototype, 'start')
  const fetch = offlineFetch()
  const adapter = openAiAdapter({
    apiKey: 'fixture-token',
    baseUrl: 'https://fixture.invalid/v1',
    models: [{ id: 'gpt-6-luna', api: 'chat-completions' }],
    fetch,
  })
  const registry = new ModelRegistry()
  const dispose = registry.install({
    id: 'fixture-openai', displayName: 'Fixture',
    setup(registrar) { registrar.registerAdapter(['fixture-openai'], adapter) },
  })
  const session = defineAgent({
    id: 'plugin-http-history', provider: 'fixture-openai', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Check the local fixture.', compaction: false, memory: { autoCaptureObjective: false },
  }).createSession({ registry })
  try {
    expect((await session.run('Read the plugin fixture.')).text).toBe('Checked.')
    expect(start).toHaveBeenCalledOnce()
    expect(JSON.parse(start.mock.calls[0]![0])).toHaveProperty('encodedHistory', true)
    expect(start.mock.results[0]?.value).toMatch(/^!\{/)
    expect(JSON.parse(String(fetch.mock.calls[0]?.[1]?.body)).messages).toContainEqual({
      role: 'user', content: 'Read the plugin fixture.',
    })
  } finally {
    await session.close()
    dispose()
    start.mockRestore()
  }
})
