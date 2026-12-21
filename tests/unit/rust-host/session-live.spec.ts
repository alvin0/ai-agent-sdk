import { expect, it } from 'vitest'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

function session(host: object) {
  const entry = requireRustRuntime().coreJsGlue('sessionFlow', [host]) as (...args: unknown[]) => unknown
  return (...args: unknown[]) => entry({ composeSessionSystem: (value: unknown) => value }, ...args)
}

it('defaults only an undefined includeSkills and uses JS truthiness otherwise', () => {
  const call = session({
    sessionProfile: () => ({ system: { source: 'owner' }, restrictedSource: 'restricted', mode: 'basic' }),
    sessionSystemInstructions: () => 'restricted',
  })
  const owner = { definition: {}, systemInstructions: () => 'owner' }
  expect(call('system', owner)).toBe('owner')
  for (const flag of [null, false, 0, '', NaN]) expect(call('system', owner, undefined, flag)).toBe('restricted')
  for (const flag of [undefined, true, 1, 'false', {}]) expect(call('system', owner, undefined, flag)).toBe('owner')
})

it('reads activated once and throws on a missing length receiver after creating the session', () => {
  const reads: string[] = []
  const call = session({
    admitInvocation: () => true,
    validateSessionSnapshot() { reads.push('validate') },
  })
  const snapshot = {
    get skills() {
      reads.push('skills')
      return { get activated() { reads.push('activated'); return undefined } }
    },
  }
  expect(() => call('restore', { id: 'agent', skillOptions: {} }, { snapshot }, () => {
    reads.push('create')
    return {}
  })).toThrow(new TypeError("Cannot read properties of undefined (reading 'length')"))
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
  const call = session({
    sessionProfile: () => ({ surface, interactive: true }),
    toolSchema: schema,
    selfCheckSchema: () => schema('check'),
    clarificationSchema: (interactive: boolean) => schema(interactive ? 'ask' : 'none'),
  })
  const result = call('surface', {}, ['a', 'b'], ['native'])
  expect(reads).toEqual(['ask', 'a', 'b', 'check'])
  expect(result).toEqual({ schemas: reads, staticSchemaCount: 1, modelTools: ['native', ...reads] })
})
