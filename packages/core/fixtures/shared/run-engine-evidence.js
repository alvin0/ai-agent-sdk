export async function assertRunEngineEvidence(sdk, agent) {
  const registry = new sdk.ModelRegistry()
  let requests = 0
  const receipts = []
  registry.registerAdapter(['offline'], new class extends sdk.ModelAdapter {
    async *stream(options) {
      if (requests++ === 0) {
        yield { type: 'block-end', index: 0, block: {
          type: 'tool-call', id: sdk.ToolCallId('fixture-lookup'), name: 'lookup', arguments: '{"index":3}',
        } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
        return
      }
      const last = options.messages.at(-1)?.content[0]
      if (last?.type !== 'tool-result' || last.isError || last.toolCallId !== 'fixture-lookup') {
        throw new Error('Expected one matching tool receipt in the next request')
      }
      yield { type: 'text-delta', index: 0, text: 'Verified.' }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const tool = agent.defineTool({
    name: 'lookup', description: 'Read the fixture.', parameters: { type: 'object' },
    execute(args) { receipts.push(args.index); return 'The row exists.' },
  })
  const session = agent.defineAgent({
    id: 'packed-engine', provider: 'offline', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Verify the report.', tools: [tool], compaction: false,
  }).createSession({ registry })
  try {
    const run = session.stream('Read the fixture.')
    const events = []
    for await (const event of run) events.push(event.type)
    const { text, outcome, report } = await run.result
    if (text !== 'Verified.' || outcome.reason.kind !== 'completed' || outcome.toolCalls !== 1
      || report.modelCalls.length !== 2 || requests !== 2 || receipts.join() !== '3'
      || !events.includes('assistant-message') || events.at(-1) !== 'agent-end') {
      throw new Error('The packed agent run returned incorrect evidence')
    }
    return true
  } finally {
    await session.close()
  }
}
