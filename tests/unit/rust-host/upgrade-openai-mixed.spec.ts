import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'openai_mixed.json')

async function sample(api: 'responses' | 'chat-completions') {
  const calls: string[] = []
  const adapter = openAiAdapter({
    api, baseUrl: 'https://example.invalid/v1', apiKey: 'fixture',
    models: [
      { id: 'chat', api: 'chat-completions' }, { id: 'default' }, { id: 'gpt-6-luna', api: 'responses' },
    ],
    fetch: async input => {
      calls.push(new URL(String(input)).pathname)
      return Response.json({ error: { message: 'offline' } }, { status: 400 })
    },
  })
  const listed = (await adapter.listModels('openai')).map(row => row.id)
  const snapshot = await adapter.modelCatalog('openai')
  expect(Object.isFrozen(snapshot.models)).toBe(true)
  for (const model of ['chat', 'gpt-6-luna', 'default', 'unlisted']) {
    const source = adapter.stream({ provider: 'openai', model, messages: [] })
    await expect(source[Symbol.asyncIterator]().next()).rejects.toBeInstanceOf(Error)
  }
  return {
    calls, listed, state: snapshot.state, revision: snapshot.revision, models: snapshot.models.map(row => row.id),
  }
}

it('publishes both OpenAI catalogs in Responses-first order and selects the configured fallback', async () => {
  const report = [await sample('responses'), await sample('chat-completions')]
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
