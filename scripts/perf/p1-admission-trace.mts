import assert from 'node:assert/strict'
import type * as Core from '@alvin0/ai-agent-sdk-core'
import type * as Agent from '@alvin0/ai-agent-sdk-core/agent'

type SDK = { core: typeof Core; agent: typeof Agent }

/** Compare observable descriptor operations, getters, and user calls on the
 * constructor/registration paths. Each invocation gets a new graph. */
export async function admissionTrace({ core, agent }: SDK) {
  const trace: Record<string, string[]> = {}
  function watch<T extends object>(name: string, target: T) {
    const reads = trace[name] = [] as string[]
    return new Proxy(target, {
      get(t, key, receiver) { reads.push('get ' + String(key)); return Reflect.get(t, key, receiver) },
      getOwnPropertyDescriptor(t, key) {
        reads.push('own ' + String(key))
        return Reflect.getOwnPropertyDescriptor(t, key)
      },
      ownKeys(t) { reads.push('keys'); return Reflect.ownKeys(t) },
    })
  }
  const tool = watch('definition', {
    name: 'read', description: 'Read a record', parameters: { type: 'object' },
    experimentalOutputSchema: { type: 'object' }, timeoutMs: 3e9, maxOutputTokens: 123,
    get execute() { return function(this: unknown) { assert.equal(this, tool); return {} } },
    get parse() { return (value: unknown) => value },
  })
  for (const [name, field] of Object.entries({
    name: ' read', description: '', timeoutMs: 0, maxOutputTokens: NaN,
  })) {
    const invalid = watch('invalid ' + name, { name: 'read', description: 'Read', parameters: {}, execute() {}, [name]: field })
    assert.throws(() => agent.defineTool(invalid), { code: 'INVALID_TOOL' })
  }
  const definition = agent.defineTool(tool)
  assert.equal(definition.timeoutMs, 2147483647)
  definition.execute({}, {} as Agent.ToolRunContext)
  const registry = new core.ModelRegistry(watch('options', {}))
  class Adapter extends core.ModelAdapter {
    override async *stream(): AsyncIterable<Core.StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
    override providerInfo(id: string) { return watch('metadata-' + id, { id, name: id }) }
  }
  const adapter = watch('adapter', new Adapter())
  const registration = registry.registerAdapter(watch('providers', ['first', 'second']), adapter)
  registration.replace(watch('next', ['third']))
  registration()
  const history = new agent.History(watch('limits', {}))
  const message = core.createTextMessage('Check the rows.')
  const reads = trace.history = [] as string[]
  const row = history.append({
    get kind() { reads.push('kind'); return 'user' as const },
    get message() { reads.push('message'); return message },
  })
  assert.equal(row, history.entries()[0])
  const fixture = agent.defineAgent({
    id: 'trace', provider: 'benchmark', model: 'gpt-6-luna', instructions: 'Check the rows.',
    mode: 'basic', tools: [definition, agent.defineTool({
      name: 'program', description: 'Run a program', parameters: {}, execute() { return {} },
    })],
  })
  const session = fixture.createSession({registry, experimentalPrograms: watch('grants', [watch('grant', {
    tool: 'program', allow: watch('allow', ['read']), maxCalls: 4, exposure: 'code-only',
  } as const)]) })
  await session.close()
  return trace
}
