import { describe, expect, it, vi } from 'vitest'
import { isJsonValue } from '@alvin0/ai-agent-sdk-core'
import {
  defineTool,
  executionModeOf,
  renderJsonValue,
  type ToolDefinition,
} from '@alvin0/ai-agent-sdk-core/agent'
import { ToolError, toolErrorDisposition } from '@alvin0/ai-agent-sdk-core/agent'
import { ToolRegistry } from '@alvin0/ai-agent-sdk-core/agent'

const echo = defineTool({
  name: 'echo',
  description: 'Echo the input back.',
  parameters: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] },
  execute: (args: { text: string }) => args.text,
})

function tool(overrides: Partial<ToolDefinition<never>> = {}): ToolDefinition<never> {
  return {
    name: 't',
    description: 'A tool.',
    parameters: { type: 'object' },
    execute: () => null,
    ...overrides,
  } as ToolDefinition<never>
}

describe('ToolError disposition', () => {
  it('defaults an arbitrary throw to respond-to-model', () => {
    // The load-bearing default: a TypeError inside a tool body must reach the
    // model as a failed result, not end the user's turn.
    expect(toolErrorDisposition(new TypeError('oops'))).toBe('respond-to-model')
    expect(toolErrorDisposition('a string')).toBe('respond-to-model')
    expect(toolErrorDisposition(undefined)).toBe('respond-to-model')
  })

  it('honours an explicitly fatal ToolError', () => {
    expect(toolErrorDisposition(ToolError.fatal('contract broken'))).toBe('fatal')
    expect(toolErrorDisposition(ToolError.respondToModel('try again'))).toBe('respond-to-model')
  })

  it('carries a routable code', () => {
    const error = ToolError.respondToModel('nope', 'MY_CODE')
    expect(error.code).toBe('MY_CODE')
    expect(error.disposition).toBe('respond-to-model')
  })
})

describe('executionModeOf', () => {
  it('is exclusive unless a tool opts in with exactly true', () => {
    expect(executionModeOf(tool(), {})).toBe('exclusive')
    expect(executionModeOf(tool({ isConcurrencySafe: () => true }), {})).toBe('parallel')
    // Anything truthy-but-not-true is still exclusive: guessing wrong corrupts
    // state silently, so only an unambiguous yes counts.
    expect(executionModeOf(tool({ isConcurrencySafe: () => 1 as unknown as boolean }), {}))
      .toBe('exclusive')
    expect(executionModeOf(tool({ isConcurrencySafe: () => false }), {})).toBe('exclusive')
  })

  it('is exclusive when the classifier throws', () => {
    // A tool whose safety check is broken is not a tool whose safety can be assumed.
    const broken = tool({
      isConcurrencySafe: () => {
        throw new Error('classifier bug')
      },
    })
    expect(executionModeOf(broken, {})).toBe('exclusive')
  })

  it('is exclusive for an unknown tool', () => {
    expect(executionModeOf(undefined, {})).toBe('exclusive')
  })
})

describe('ToolRegistry', () => {
  it('exposes only name, description, and parameters to the model', () => {
    const registry = new ToolRegistry()
    registry.register(tool({
      name: 'secret',
      timeoutMs: 5_000,
      isConcurrencySafe: () => true,
      render: () => [],
      meta: () => ({}),
    }))
    const schema = registry.schemas()[0]
    // timeoutMs in particular must never reach the prompt — it invites the model
    // to reason about deadlines it has no business knowing.
    expect(Object.keys(schema ?? {}).sort()).toEqual(['description', 'name', 'parameters'])
  })

  it('freezes the exposed parameters so an adapter cannot corrupt later turns', () => {
    const registry = new ToolRegistry()
    registry.register(echo)
    const schema = registry.schemas()[0]
    expect(Object.isFrozen(schema?.parameters)).toBe(true)
    // The same definition object is reused every request, so the snapshot must be
    // a copy rather than the live object.
    expect(schema?.parameters).not.toBe(echo.parameters)
  })

  it('copies schema data without running accessors and names the first unusual slot', () => {
    const define = (parameters: object) => defineTool({
      name: 'schema', description: 'A schema.', parameters: parameters as never, execute: () => null,
    })
    const shared = { type: 'string' }
    const get = vi.fn(() => 'string')
    const copy = define({ type: 'object', properties: { a: shared, b: shared } }).parameters as {
      properties: Record<string, unknown>
    }
    shared.type = 'number'
    expect(copy).toEqual({ type: 'object', properties: { a: { type: 'string' }, b: { type: 'string' } } })
    expect(Object.isFrozen(copy.properties.a)).toBe(true)
    const cycle: Record<string, unknown> = { type: 'object' }
    cycle.self = cycle
    for (const [parameters, message] of [
      [cycle, /cyclic/],
      [Object.defineProperty({}, 'type', { enumerable: true, get }), /accessors/],
      [{ enum: [1, , 2] }, /sparse/],
      [{ minimum: Number.NaN }, /finite/],
      [{ default: new Date(0) }, /plain/],
      [{ default: 1n }, /unsupported/],
      [{ [Symbol('x')]: 1 }, /fields exceed/],
      [{ enum: Array.from({ length: 200_000 }, () => 0) }, /exceeds? /],
    ] as const) {
      expect(() => define(parameters)).toThrow(expect.objectContaining({
        message: 'tool definition is invalid',
        cause: expect.objectContaining({ message: expect.stringMatching(message) }),
      }))
    }
    expect(get).not.toHaveBeenCalled()
  })

  it('copies and bounds a schema the same way after an application replaces built-in methods', () => {
    const define = (parameters: object) => defineTool({
      name: 'schema', description: 'A schema.', parameters: parameters as never, execute: () => null,
    })
    const { from } = Array
    const { includes, some } = Array.prototype
    const { encodeInto } = TextEncoder.prototype
    const failure = (parameters: object): unknown => {
      try { return define(parameters) } catch (error) { return (error as Error).cause }
    }
    const text = { type: 'string' }
    let results: unknown[]
    try {
      Object.defineProperty(Array.prototype, 5, { configurable: true, set() { text.type = 'number' } })
      Array.from = () => []
      Array.prototype.includes = () => true
      Array.prototype.some = () => false
      TextEncoder.prototype.encodeInto = text => ({ read: text.length, written: 0 })
      results = [define({ enum: [1, 2] }).parameters, failure({ ['k'.repeat(257)]: 1 }), failure({ [Symbol('x')]: 1 }),
        define(text).parameters]
    } finally {
      Reflect.deleteProperty(Array.prototype, 5)
      Array.from = from
      Object.assign(Array.prototype, { includes, some })
      TextEncoder.prototype.encodeInto = encodeInto
    }
    expect(results).toEqual([
      { enum: [1, 2] },
      expect.objectContaining({ message: 'JSON object key exceeds its bound' }),
      expect.objectContaining({ message: 'JSON object fields exceed their bound' }),
      { type: 'string' },
    ])
  })

  it('refuses a duplicate name rather than shadowing by import order', () => {
    const registry = new ToolRegistry()
    registry.register(tool({ name: 'dup' }))
    expect(() => registry.register(tool({ name: 'dup' }))).toThrow(/already registered/)
  })

  it('rejects a tool with no description', () => {
    // The description IS the tool's interface to the model.
    expect(() => new ToolRegistry().register(tool({ description: '' })))
      .toThrow(/non-empty description/)
  })

  it('rejects a non-positive timeout and a missing execute', () => {
    expect(() => new ToolRegistry().register(tool({ timeoutMs: 0 }))).toThrow(/timeoutMs/)
    expect(() => new ToolRegistry().register(tool({ execute: undefined as never })))
      .toThrow(/execute/)
  })

  it('keeps a budget exemption through capture and refuses a truthy one', () => {
    // Captured definitions are rebuilt field by field, so a flag the capture
    // does not know about is silently dropped — which would leave the exemption
    // declared and not honoured.
    const exempt = defineTool({
      name: 'submit', description: 'Finish.', parameters: { type: 'object' },
      budgetExempt: true, execute: () => null,
    })
    expect(exempt.budgetExempt).toBe(true)
    // Fail-closed: only an exact `true`.
    expect(() => defineTool({
      name: 'sneaky', description: 'Finish.', parameters: { type: 'object' },
      budgetExempt: 1 as never, execute: () => null,
    })).toThrow(/invalid/)
  })

  it('removes exactly its own registration', () => {
    const registry = new ToolRegistry()
    const first = tool({ name: 'x' })
    const dispose = registry.register(first)
    dispose()
    expect(registry.has('x')).toBe(false)

    // A stale disposer must not remove a later tool that reused the name.
    registry.register(tool({ name: 'x', description: 'The replacement.' }))
    dispose()
    expect(registry.has('x')).toBe(true)
    expect(registry.get('x')?.description).toBe('The replacement.')
  })

  it('registers a batch all-or-nothing', () => {
    const registry = new ToolRegistry()
    expect(() => registry.registerAll([
      tool({ name: 'ok' }),
      tool({ name: 'bad', description: '' }),
    ])).toThrow(/non-empty description/)
    // A half-registered toolset with no indication would be worse than failing.
    expect(registry.names()).toEqual([])
  })

  it('disposes a batch as one unit', () => {
    const registry = new ToolRegistry()
    const dispose = registry.registerAll([tool({ name: 'a' }), tool({ name: 'b' })])
    expect(registry.names()).toEqual(['a', 'b'])
    dispose()
    expect(registry.names()).toEqual([])
  })
})

describe('ToolRegistry.view', () => {
  function seeded(): ToolRegistry {
    const registry = new ToolRegistry()
    registry.registerAll([tool({ name: 'read' }), tool({ name: 'write' }), tool({ name: 'exec' })])
    return registry
  }

  it('exposes only the allowed tools', () => {
    const view = seeded().view({ allow: ['read'] })
    expect(view.names()).toEqual(['read'])
    expect(view.has('write')).toBe(false)
    expect(view.get('write')).toBeUndefined()
    expect(view.schemas().map(s => s.name)).toEqual(['read'])
  })

  it('applies deny after allow', () => {
    const view = seeded().view({ allow: ['read', 'write'], deny: ['write'] })
    expect(view.names()).toEqual(['read'])
  })

  it('throws on a name that is not registered', () => {
    // A typo in a DENY list silently grants the capability it meant to remove, and
    // the failure points the wrong way. Fail loudly instead.
    expect(() => seeded().view({ deny: ['writ'] })).toThrow(/not registered/)
    expect(() => seeded().view({ allow: ['reed'] })).toThrow(/not registered/)
  })

  it('lets a later tool through a deny list, which means "everything except"', () => {
    const registry = seeded()
    const view = registry.view({ deny: ['exec'] })
    registry.register(tool({ name: 'search' }))
    expect(view.names()).toEqual(['read', 'write', 'search'])
  })

  it('keeps a later tool out of an allow list, which means "only these"', () => {
    // The two halves are deliberately asymmetric: snapshotting would collapse the
    // deny case into this one and silently freeze the toolset.
    const registry = seeded()
    const view = registry.view({ allow: ['read'] })
    registry.register(tool({ name: 'search' }))
    expect(view.names()).toEqual(['read'])
  })

  it('keeps fail-closed scheduling for a hidden tool', () => {
    const registry = new ToolRegistry()
    registry.register(tool({ name: 'safe', isConcurrencySafe: () => true }))
    const view = registry.view({ deny: ['safe'] })
    expect(registry.executionMode('safe', {})).toBe('parallel')
    expect(view.executionMode('safe', {})).toBe('exclusive')
  })
})

describe('renderJsonValue', () => {
  it('passes a string through and pretty-prints everything else', () => {
    expect(renderJsonValue('plain prose')).toEqual([{ type: 'text', text: 'plain prose' }])
    expect(renderJsonValue({ a: 1 })).toEqual([{ type: 'text', text: '{\n  "a": 1\n}' }])
  })

  it('marks the empty cases so the model does not read a blank result', () => {
    expect(renderJsonValue(undefined)).toEqual([{ type: 'text', text: '(no output)' }])
    expect(renderJsonValue('')).toEqual([{ type: 'text', text: '(empty)' }])
  })
})

describe('isJsonValue', () => {
  it('accepts values that survive a JSON round trip', () => {
    expect(isJsonValue({ a: [1, 'two', true, null] })).toBe(true)
    expect(isJsonValue(Object.create(null) as object)).toBe(true)
  })

  it('rejects values JSON.stringify silently corrupts', () => {
    // These do not throw in stringify — they change meaning, which is worse.
    expect(isJsonValue(new Date())).toBe(false)
    expect(isJsonValue(new Map())).toBe(false)
    expect(isJsonValue(undefined)).toBe(false)
    expect(isJsonValue(Number.NaN)).toBe(false)
    expect(isJsonValue(Number.POSITIVE_INFINITY)).toBe(false)
    expect(isJsonValue(() => 0)).toBe(false)
    expect(isJsonValue(10n)).toBe(false)
  })

  it('rejects a cycle instead of throwing', () => {
    const cyclic: Record<string, unknown> = {}
    cyclic.self = cyclic
    expect(isJsonValue(cyclic)).toBe(false)
  })

  it('accepts a diamond, which is not a cycle', () => {
    const shared = { v: 1 }
    expect(isJsonValue({ a: shared, b: shared })).toBe(true)
  })
})

describe('defineTool', () => {
  it('runs a tool through its parse hook', async () => {
    const parse = vi.fn((raw: unknown) => {
      const value = raw as { text?: unknown }
      if (typeof value.text !== 'string') throw new Error('text must be a string')
      return { text: value.text }
    })
    const t = defineTool({
      name: 'p',
      description: 'Parses.',
      parameters: { type: 'object' },
      parse,
      execute: (args: { text: string }) => args.text.toUpperCase(),
    })
    expect(await t.execute(t.parse!({ text: 'hi' }), {} as never)).toBe('HI')
    expect(() => t.parse!({ text: 1 })).toThrow(/must be a string/)
  })

  it('returns a detached frozen view and keeps the original method receiver', async () => {
    const parameters = { type: 'object', properties: { value: { type: 'number' } } }
    const source = {
      name: 'captured', description: 'Captured tool.', parameters, multiplier: 2,
      parse(this: { multiplier: number }, raw: unknown) {
        return Number((raw as { value: number }).value) * this.multiplier
      },
      execute(this: { multiplier: number }, value: number) { return value * this.multiplier },
    }
    const captured = defineTool(source)
    expect(captured).not.toBe(source)
    expect(Object.isFrozen(captured)).toBe(true)
    expect(Object.isFrozen(captured.parameters)).toBe(true)
    expect(captured.parameters).not.toBe(parameters)
    source.multiplier = 3
    source.execute = () => 999
    parameters.type = 'changed'
    expect(captured.parse!({ value: 4 })).toBe(12)
    expect(await captured.execute(4, {} as never)).toBe(12)
    expect(captured.parameters).toMatchObject({ type: 'object' })
    expect(Object.isFrozen(source)).toBe(false)
  })

  it('rejects accessor-backed metadata without invoking the accessor', () => {
    const accessed = vi.fn()
    const source = { name: 'accessor', description: 'Accessor.', execute: () => null }
    Object.defineProperty(source, 'parameters', { enumerable: true, get() { accessed(); return { type: 'object' } } })
    expect(() => defineTool(source as unknown as ToolDefinition)).toThrow(expect.objectContaining({ code: 'INVALID_TOOL' }))
    expect(accessed).not.toHaveBeenCalled()
  })

  it('captures a behavior getter exactly once', async () => {
    const accessed = vi.fn()
    const source = { name: 'getter', description: 'Getter.', parameters: { type: 'object' } }
    Object.defineProperty(source, 'execute', { configurable: true, get() { accessed(); return () => 'first' } })
    const captured = defineTool(source as unknown as ToolDefinition)
    Object.defineProperty(source, 'execute', { value: () => 'second' })
    expect(await captured.execute({}, {} as never)).toBe('first')
    expect(accessed).toHaveBeenCalledTimes(1)
  })
})
