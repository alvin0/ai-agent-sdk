import { defineAgent } from '../../../../packages/core/src/agent/define/definition.ts'
import { ModelAdapter } from '../../../../packages/core/src/contract/adapter.ts'
import { ModelRegistry } from '../../../../packages/core/src/runtime/registry.ts'
import type { GenerateOptions } from '../../../../packages/core/src/contract/index.ts'
import type { StreamChunk } from '../../../../packages/core/src/stream/index.ts'

class FixtureAdapter extends ModelAdapter {
  readonly requests: GenerateOptions[] = []
  async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
    this.requests.push(options)
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'recorded response' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

export async function replaySession(): Promise<Record<string, unknown>> {
  const registry = new ModelRegistry()
  const adapter = new FixtureAdapter()
  registry.registerAdapter(['fixture'], adapter)
  const definition = defineAgent({
    id: 'fixture-agent', provider: 'fixture', model: 'gpt-6-luna', instructions: 'Answer the prompt.',
    effort: 'low', maxTokens: 20,
  })
  const hooks: string[] = []
  const runtime = { registry, lifecycleHooks: {
    SessionStart: [{ handler: () => { hooks.push('start') } }],
    SessionEnd: [{ handler: () => { hooks.push('end') } }],
  } }
  const session = definition.createSession({ ...runtime, conversationId: 'fixture-conversation' })
  const handle = session.stream('hello')
  const running = session.isRunning
  const events: string[] = []
  for await (const event of handle) events.push(event.type)
  const response = await handle.result
  await session.whenIdle()
  const snapshot = session.snapshot()
  await session.close()
  const resumed = definition.resumeSession({ ...runtime, snapshot })
  await resumed.run('again', { model: { provider: 'fixture', model: 'gpt-6-luna' }, maxTokens: 30 })
  await resumed.close()
  return {
    running, idle: !resumed.isRunning, hooks,
    conversationId: resumed.conversationId, text: response.text, status: response.report.status,
    terminalEvents: events.filter(event => event.endsWith('-end') && !event.startsWith('span-')),
    requestCount: adapter.requests.length, persistedEvents: snapshot.history.entries.map(entry => entry.event.kind),
  }
}
