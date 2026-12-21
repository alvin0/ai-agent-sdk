import { ModelAdapter, ModelRegistry, ToolCallId, type GenerateOptions, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { createManagedAgentTeam, defineAgent } from '@alvin0/ai-agent-sdk-core/agent'

/** A quiet mention directs the lead to a thread. No model or network required. */
export async function boardExample() {
  const registry = new ModelRegistry()
  const evidence = 'The cache hit rate rose from 60% to 91%.'
  const seen = new Set<string>()
  registry.registerAdapter(['offline'], new class extends ModelAdapter {
    override async *stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
      const worker = options.system?.includes("managed worker 'audit'")
      const name = worker ? 'post' : 'read_post'
      if (!seen.has(name)) {
        if (!options.tools?.some(tool => tool.name === name)) throw new Error('Missing ' + name)
        seen.add(name)
        const preview = options.messages.flatMap(message => message.content)
          .find(block => block.type === 'text' && block.text.includes('Use read_post for the rest'))
        const id = preview?.type === 'text' && /post_id: (p\d+)/.exec(preview.text)?.[1]
        if (!worker && !id) throw new Error('Missing quiet board preview')
        const args = worker
          ? { channel: 'audit', text: evidence, request_id: 'finding-1', mentions: ['/root'] }
          : { post_id: id }
        yield { type: 'block-end', index: 0, block: { type: 'tool-call',
          id: ToolCallId(name), name, arguments: JSON.stringify(args) } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
        return
      }
      const result = options.messages.flatMap(message => message.content)
        .filter(block => block.type === 'tool-result').at(-1)
      const content = result?.content.find(block => block.type === 'text')
      if (content?.type !== 'text' || result?.isError) throw new Error('Expected successful board result')
      const record = JSON.parse(content.text)
      const text = worker ? 'Posted.' : record.author + ' reported ' + record.text
      yield { type: 'block-end', index: 0, block: { type: 'text', text } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const team = createManagedAgentTeam({
    registry, delegationMode: 'explicit',
    lead: defineAgent({ id: 'lead', provider: 'offline', model: 'gpt-6-luna',
      mode: 'basic', instructions: 'Report the posted evidence.' }),
    messageBoard: { channels: [{ name: 'audit', post: ['/root/audit'] }] },
  })
  try {
    await team.spawn({ name: 'audit', task: 'Post the hit rate to audit and mention the lead.' })
    await team.awaitWorker('audit')
    return (await team.run('What evidence arrived?')).text
  } finally {
    await team.dispose()
    await team.team.dispose()
  }
}
