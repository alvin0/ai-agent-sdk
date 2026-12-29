import { expect, it } from 'vitest'
import { projectCallable } from '../../../packages/core/src/internal/rust-host/run-engine-session.ts'
import { profileFacts } from '../../../packages/core/src/internal/rust-host/session-bindings.ts'
import { restoreSession } from '../../../packages/core/src/internal/rust-host/session-opening.ts'
import { projectSurface } from '../../../packages/core/src/internal/rust-host/session-projection.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

function session(host: object) {
  const entry = requireRustRuntime().coreJsGlue('sessionFlow', [host]) as (...args: unknown[]) => unknown
  return (...args: unknown[]) => entry({ composeSessionSystem: (value: unknown) => value }, ...args)
}

it('defaults only an undefined includeSkills and uses JS truthiness otherwise', () => {
  const call = session({
    sessionProfile: () => ({ system: { source: 'owner' }, restrictedSource: 'restricted', mode: 'basic' }),
    renderSession: (_owner: object, _profile: object, _extra: unknown, source: string) => source,
  })
  const owner = { definition: {}, systemInstructions: () => 'owner' }
  expect(call('system', owner)).toBe('owner')
  for (const flag of [null, false, 0, '', NaN]) expect(call('system', owner, undefined, flag)).toBe('restricted')
  for (const flag of [undefined, true, 1, 'false', {}]) expect(call('system', owner, undefined, flag)).toBe('owner')
})

it('reads activated once and throws on a missing length receiver after creating the session', () => {
  const reads: string[] = []
  const validate = () => { reads.push('validate') }
  const snapshot = {
    get skills() {
      reads.push('skills')
      return { get activated() { reads.push('activated'); return undefined } }
    },
  }
  expect(() => restoreSession({ id: 'agent', skillOptions: {} } as never, { snapshot } as never, () => {
    reads.push('create')
    return {} as never
  }, validate)).toThrow(new TypeError("Cannot read properties of undefined (reading 'length')"))
  expect(reads).toEqual(['validate', 'create', 'skills', 'activated'])
})

it('uses the admitted schema sections, runtime boundary and model order', () => {
  const reads: string[] = []
  const surface = {
    schemas: ['clarification', 'callable', 'selfCheck'],
    runtimeAfter: 'clarification',
    model: ['native', 'schemas'],
  }
  const schema = (name: string) => { reads.push(name); return name }
  const effects = {
    handles: (values: string[]) => values.slice(),
    projectCallable, toolSchema: schema,
    selfCheckSchema: () => schema('check'),
    clarificationSchema: (interactive: boolean) => schema(interactive ? 'ask' : 'none'),
  }
  const result = projectSurface(surface as never, true, ['a', 'b'] as never, ['native'] as never, effects as never)
  expect(reads).toEqual(['ask', 'a', 'b', 'check'])
  expect(result).toEqual({ schemas: reads, staticSchemaCount: 1, modelTools: ['native', ...reads] })
})

it('projects one ordered receipt even for large catalogs and stops at the first throwing getter', () => {
  const reads: string[] = []
  const failure = new Error('schema getter')
  const tools = Array.from({ length: 128 }, (_, i) => ({
    get name() {
      reads.push('name ' + i)
      if (i === 2) throw failure
      return String(i)
    },
  }))
  let packets = 0
  const surface = { schemas: ['callable'], runtimeAfter: 'callable', model: ['schemas'] }
  const effects = {
    toolSchema: (tool: typeof tools[number]) => tool.name,
    projectCallable(batch: typeof tools, schema: (tool: typeof tools[number]) => string) {
      packets++
      return projectCallable(batch, schema)
    },
  }
  let caught: unknown
  try { projectSurface(surface as never, false, tools as never, [], effects as never) } catch (error) { caught = error }
  expect(caught).toBe(failure)
  expect(packets).toBe(1)
  expect(reads).toEqual(['name 0', 'name 1', 'name 2'])
})

it('re-reads each runtime limit in order and stops on the original throwing getter', () => {
  const reads: string[] = []
  const failure = new Error('duration')
  const options = {
    get tools() { reads.push('tools'); return [] },
    get team() { reads.push('team'); return undefined },
    get runtimeLimits() {
      reads.push('limits')
      return new Proxy({}, {
        get(_, key) {
          reads.push(String(key))
          if (key === 'maxToolDurationMs') throw failure
          return undefined
        },
      })
    },
  }
  const definition = { skills: [], get mode() { reads.push('mode'); return 'basic' } }
  let caught: unknown
  try {
    profileFacts(definition as never, options as never)
  } catch (error) { caught = error }
  expect(caught).toBe(failure)
  expect(reads).toEqual(['tools', 'team', 'mode', 'limits', 'maxParallelToolCalls',
    'limits', 'finalizeSteps', 'limits', 'maxTotalTokens', 'limits', 'maxTurnDurationMs',
    'limits', 'maxToolDurationMs'])
})
