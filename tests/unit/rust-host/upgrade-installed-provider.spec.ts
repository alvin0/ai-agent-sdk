import { expect, it } from 'vitest'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { openAiPlugin } from '@alvin0/ai-agent-sdk-provider-openai'
import { frames, text } from './upgrade-stream-pipeline-fixture'

it('shares provider definitions while each runtime owns activation, credentials and disposal', async () => {
  const trace: string[] = []
  const plugin = openAiPlugin({
    id: 'east', routes: ['local'], defaultModel: 'gpt-6-luna',
    apiKey: {
      kind: 'credential-source', apiVersion: 1, id: 'key',
      resolve({ signal }) {
        trace.push(signal.aborted ? 'aborted' : 'resolve')
        return 'credential-' + trace.length
      },
    },
    fetch: async (url, init) => {
      trace.push(String(url), new Headers(init?.headers).get('authorization') ?? 'missing')
      return new Response(frames('responses').join(''), { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const first = await createAgentRuntime({ providers: [plugin] })
  const second = await createAgentRuntime({ providers: [plugin] })
  expect(trace).toEqual([])
  expect(Object.isFrozen(plugin)).toBe(true)
  for (const runtime of [first, second]) {
    const agent = runtime.agent({
      id: 'agent', instructions: 'Test', model: { provider: 'local', id: 'gpt-6-luna' },
    })
    const session = agent.createSession({})
    try {
      expect((await session.run('hi')).text).toBe(text)
    } finally {
      await session.close()
      await runtime.close()
    }
  }
  expect(trace).toEqual([
    'resolve', 'https://api.openai.com/v1/responses', 'Bearer credential-1',
    'resolve', 'https://api.openai.com/v1/responses', 'Bearer credential-4',
  ])
})
