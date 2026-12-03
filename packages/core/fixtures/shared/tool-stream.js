export async function assertToolStream({ ModelAdapter, createAgentRuntime, defineTool, ToolCallId }) {
  const sequence = []
  const adapter = createToolStreamAdapter(ModelAdapter, sequence, ToolCallId)
  const runtime = await createAgentRuntime({ providers: [{
    kind: 'model-provider-plugin', apiVersion: 1, id: 'stream', displayName: 'Stream',
    routes: ['stream'], defaultModel: { provider: 'stream', id: 'model' },
    setup(registrar) { registrar.registerAdapter(['stream'], adapter) },
  }] })
  try {
    const agent = runtime.agent({ id: 'stream', instructions: 'Look up one value.', compaction: false,
      tools: [defineFixtureTool(defineTool, sequence)],
    })
    const session = agent.createSession(createToolSessionOptions(sequence))
    assertToolStreamEvidence({ sequence, ...await readToolStream(session.stream('Go.')) })
    sequence.length = 0
    await assertInvalidApproval(agent, sequence)
  } finally { await runtime.close() }
}

async function readToolStream(handle) {
  const parts = []
  for await (const event of handle) {
    if (event.type === 'assistant-delta' || event.type === 'text-end') parts.push([event.type, event.text])
    if (event.type === 'tool-call') parts.push([event.type, event.callId])
    if (event.type === 'tool-result') parts.push([event.type, event.callId, event.status, event.output.content])
  }
  const result = await handle.result
  const report = await handle.report
  return { parts, text: result.text, completed: result.completed,
    reportStatus: report.status, reportsMatch: result.report === report, calls: report.modelCalls.length,
  }
}

async function assertInvalidApproval(agent, sequence) {
  const session = agent.createSession(createToolSessionOptions(sequence, 'allow\0'))
  const handle = session.stream('Go.')
  const result = handle.result.then(() => undefined, error => error)
  for await (const _event of handle) { /* drain */ }
  const error = await result
  const report = await handle.report
  if (error?.code !== 'INVALID_APPROVAL_DECISION'
    || sequence.includes('tool-enter') || report.modelCalls.length !== 1) {
    throw new Error(`packed malformed approval did not fail closed: ${JSON.stringify({ sequence, code: error?.code })}`)
  }
}

function assertToolStreamEvidence(actual) {
  const expected = {
    sequence: ['provider-tool', 'ask', 'approved', 'tool-enter', 'tool-exit', 'replace', 'provider-answer', 'turn-end'],
    parts: [
      ['tool-call', 'lookup-1'], ['tool-result', 'lookup-1', 'completed', [{ type: 'text', text: 'gold' }]],
      ['assistant-delta', 'Found '], ['assistant-delta', 'gold.'], ['text-end', 'Found gold.'],
    ],
    text: 'Found gold.', completed: true, reportStatus: 'success', reportsMatch: true, calls: 2,
  }
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    throw new Error(`packed tool/stream contract failed: ${JSON.stringify(actual)}`)
  }
}

function createToolSessionOptions(sequence, approval = 'allow') {
  return {
    hooks: {
      async onTurnEnd() { await Promise.resolve(); sequence.push('turn-end') },
    },
    approvals: { async request() {
      await Promise.resolve()
      sequence.push('approved')
      return approval
    } },
    interceptors: [{
      name: 'fixture-policy',
      async before() { sequence.push('ask'); return { kind: 'ask' } },
      async after() { sequence.push('replace'); return { kind: 'replace', content: [{ type: 'text', text: 'gold' }] } },
    }],
  }
}

function defineFixtureTool(defineTool, sequence) {
  return defineTool({ name: 'lookup', description: 'Read a value.', parameters: { type: 'object' },
    async execute() {
      sequence.push('tool-enter')
      await Promise.resolve()
      sequence.push('tool-exit')
      return { value: 'gold' }
    },
  })
}

function createToolStreamAdapter(ModelAdapter, sequence, toolCallId) {
  return new class extends ModelAdapter {
    async * stream(request) {
      if (sequence.length === 0) {
        sequence.push('provider-tool')
        yield { type: 'block-end', index: 0, block: {
          type: 'tool-call', id: toolCallId('lookup-1'), name: 'lookup', arguments: '{}',
        } }
        yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 2 } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
        return
      }
      sequence.push('provider-answer')
      assertProviderToolResult(request)
      yield { type: 'block-start', index: 0, blockType: 'text' }
      yield { type: 'text-delta', index: 0, text: 'Found ', phase: 'final-answer' }
      yield { type: 'text-delta', index: 0, text: 'gold.', phase: 'final-answer' }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'Found gold.', phase: 'final-answer' } }
      yield { type: 'text-delta', index: 0, text: 'ignored after block end', phase: 'final-answer' }
      yield { type: 'usage', usage: { inputTokens: 2, outputTokens: 1 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }()
}

function assertProviderToolResult(request) {
  const toolResult = request.messages.flatMap(message => message.content).find(block => block.type === 'tool-result')
  if (toolResult?.toolCallId !== 'lookup-1' || toolResult.content[0]?.text !== 'gold' || toolResult.isError === true) {
    throw new Error('packed provider received the wrong tool result')
  }
}
