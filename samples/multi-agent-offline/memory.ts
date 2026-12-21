import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { createManagedAgentTeam, defineAgent } from '@alvin0/ai-agent-sdk-core/agent'

/** The worker writes a finding. The lead searches for its provenance. No network. */
export async function sharedMemoryExample() {
  const registry = new ModelRegistry()
  const seen = new Set<string>()
  registry.registerAdapter(['offline'], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      const worker = options.system?.includes("managed worker 'audit'")
      const name = worker ? 'memory_note' : 'memory_read'
      if (!seen.has(name)) {
        if (!options.tools?.some(tool => tool.name === name)) throw new Error('Missing ' + name)
        seen.add(name)
        const args = worker ? { kind: 'fact', text: 'Latency fell to 40 ms.' } : { query: 'latency', limit: 1 }
        yield { type: 'block-end', index: 0, block: { type: 'tool-call',
          id: ToolCallId(name), name, arguments: JSON.stringify(args) } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
        return
      }
      const result = options.messages.flatMap(message => message.content)
        .filter(block => block.type === 'tool-result').at(-1)
      const content = result?.content.find(block => block.type === 'text')
      if (content?.type !== 'text') throw new Error('Expected memory tool output')
      const text = worker ? 'Audit recorded.' : JSON.parse(content.text).items[0].text as string
      yield { type: 'block-end', index: 0, block: { type: 'text', text } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const team = createManagedAgentTeam({
    registry, delegationMode: 'explicit',
    lead: defineAgent({ id: 'lead', provider: 'offline', model: 'gpt-6-luna',
      mode: 'basic', instructions: 'Summarize the rollout evidence.' }),
    memory: { seed: [{ id: 'goal', kind: 'objective', text: 'Verify the cache rollout.' }] },
  })
  try {
    await team.spawn({ name: 'audit', task: 'Check latency and record the measurement.', fork: 'memory' })
    await team.awaitWorker('audit')
    return (await team.run('What did the latency audit find?')).text
  } finally {
    await team.dispose()
    await team.team.dispose()
  }
}
