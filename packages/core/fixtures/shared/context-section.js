const producer = 'context-section:fixture'

function belongs(message) {
  return message.source.kind === 'app' && message.source.producer === producer
}

function textOf(message) {
  return message.content.filter(block => block.type === 'text').map(block => block.text).join('')
}

function appendSection(history, createUserMessage, text, surfaceOp) {
  const message = createUserMessage({ source: { kind: 'app', producer }, content: [{ type: 'text', text }] })
  history.append({ kind: 'user', message }, surfaceOp)
}

function fixtureSection(defineContextSection, reads, observed) {
  return defineContextSection({
    id: 'fixture', retractionText: 'retired',
    resolve(input) {
      observed.push(input.current?.revision)
      if (observed.length === 1) return {
        get revision() { reads.push('revision'); return 'r2' },
        get text() { reads.push('text'); return 'seed' },
      }
      if (observed.length === 2) return { revision: 'r2', text: 'seed' }
      if (observed.length === 3) return { revision: 'too-large', text: 'x'.repeat(262145) }
      return undefined
    },
  })
}

function fixtureRegistry({ ModelAdapter, ModelRegistry, ToolCallId }, seen) {
  const registry = new ModelRegistry()
  registry.registerAdapter(['context'], new class extends ModelAdapter {
    async * stream(options) {
      seen.push(options.messages.filter(belongs).map(textOf))
      const round = seen.length
      if (round < 5) {
        yield { type: 'block-end', index: 0, block: {
          type: 'tool-call', id: ToolCallId(`context-${round}`), name: round === 2 ? 'replace_section' : 'noop',
          arguments: '{}',
        } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else {
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }
  }())
  return registry
}

function fixtureTools({ ToolRegistry, defineTool, createUserMessage }, history) {
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'noop', description: 'Retain the context section.', parameters: { type: 'object' },
    execute: () => 'ok',
  }))
  tools.register(defineTool({
    name: 'replace_section', description: 'Replace the visible context section.', parameters: { type: 'object' },
    execute() {
      const seq = history.surface().find(node => belongs(node.message)).seq
      appendSection(history, createUserMessage, 'shifted', { op: 'replace', from: seq, to: seq, targets: [seq] })
      return 'ok'
    },
  }))
  return tools
}

/** Exercise adopted, replaced, oversized and retracted sections through a real turn. */
export async function assertContextSection(sdk, agent) {
  const { defineContextSection, createUserMessage, createTextMessage } = sdk
  const { History, runTurn } = agent
  const history = new History()
  appendSection(history, createUserMessage, 'seed')
  history.append({ kind: 'user', message: createTextMessage('go') })
  const reads = [], observed = [], seen = []
  const registry = fixtureRegistry(sdk, seen)
  const tools = fixtureTools({ ...sdk, ...agent }, history)
  for await (const _event of runTurn({ registry, history, tools, config: { provider: 'context', model: 'test' },
    contextSections: [fixtureSection(defineContextSection, reads, observed)],
  })) { /* drain */ }
  const evidence = {
    reads,
    observed,
    seen,
    persisted: history.entries().flatMap(({ event }) =>
      event.kind === 'user' && belongs(event.message) ? [textOf(event.message)] : []),
  }
  const expected = {
    reads: ['revision', 'text', 'revision', 'text', 'revision'],
    observed: [undefined, 'r2', undefined, undefined, undefined],
    seen: [['seed'], ['seed'], ['shifted'], ['retired'], ['retired']],
    persisted: ['seed', 'shifted', 'retired'],
  }
  if (JSON.stringify(evidence) !== JSON.stringify(expected)) {
    throw new Error(`context section reconciliation changed: ${JSON.stringify(evidence)}`)
  }
  return true
}
