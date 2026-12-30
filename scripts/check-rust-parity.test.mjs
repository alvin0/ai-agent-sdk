import assert from 'node:assert/strict'
import test from 'node:test'
import { checkProgress, render, validate } from './rust-parity/matrix.mjs'

const feature = {
  id: 'answers', area: 'agent', title: 'Get an answer', state: 'done',
  exports: { core: 'Agent AgentInput' }, fields: { 'core:AgentInput': 'model' },
  for: { Agent: 'Agent', AgentInput: ['AgentBuilder', 'AgentDefinition'], model: 'AgentBuilder::model' },
  rust: ['Agent'], tests: ['consumer/agent::parity'], fixtures: ['upgrade-example'],
}
const glue = [{ modules: ['core/js_glue.rs'], kind: 'runtime', decision: 'Invoke callbacks', core: 'run_engine' }]
const inventory = {
  api: ['core:Agent', 'core:AgentInput', 'core:AgentInput.model'], modules: ['core/js_glue.rs'],
  passed: new Set(feature.tests), fixtures: new Set(feature.fixtures), previous: [feature],
}
const check = (values = {}, overrides = {}) =>
  validate([{ ...feature, ...values }], glue, { ...inventory, ...overrides })

test('account for all exported declarations and fields exactly once', () => {
  check()
  assert.throws(() => check({}, { api: [...inventory.api, 'core:NewExport'] }), /NewExport/)
  assert.throws(() => check({ fields: {} }), /AgentInput.model/)
  assert.throws(() => check({ exports: { core: 'Agent Agent AgentInput' } }), /duplicate.*Agent/i)
})
test('done requires real passing public tests, a fixture and a Rust entry point', () => {
  assert.throws(() => check({ tests: [] }), /test/)
  assert.throws(() => check({}, { passed: new Set() }), /parity/)
  assert.throws(() => check({ rust: [] }), /Rust/)
  assert.throws(() => check({ rust: ['core::Agent'] }), /core::Agent/)
  assert.throws(() => check({}, { fixtures: new Set() }), /upgrade-example/)
})
test('a finished capability cannot silently disappear or be downgraded', () => {
  assert.throws(() => check({ state: 'partial', open: 'context' }), /regress/)
  assert.throws(() => check({ id: 'another' }), /regress/)
})
test('a new glue module needs an owner', () => {
  assert.throws(() => check({}, { modules: [...inventory.modules, 'core/js_glue/new.rs'] }), /new.rs/)
})
test('declaration walk includes type-only reexports, inherited options and non-common union fields', async () => {
  const { declarations } = await import('./rust-parity/declarations.mjs')
  const api = new Set(declarations())
  for (const name of ['core:AgentDefinitionInput', 'core/agent:AgentDefinitionInput.effort',
    'core:RuntimeAgentLimits.maxTotalTokens', 'core:RetryPolicyConfig.maxRetries']) {
    assert.ok(api.has(name), name)
  }
  assert.equal([...api].some(name => name.startsWith('core:LifecycleHooksConfig.__@')), false)
})

test('a completed row maps every name and points at concrete setters', () => {
  const mapped = (values) => check({ for: { ...feature.for, ...values } })
  assert.throws(() => check({ for: undefined }), /Agent/)
  assert.throws(() => check({ for: { Agent: 'Agent', model: 'AgentBuilder::model' } }), /AgentInput/)
  assert.throws(() => mapped({ model: 'AgentBuilder' }), /model/)
  assert.throws(() => mapped({ model: ['AgentBuilder::model', 'Agent'] }), /model/)
  assert.throws(() => mapped({ Gone: 'Agent' }), /Gone/)
  assert.throws(() => mapped({ AgentInput: [] }), /AgentInput/)
  assert.throws(() => mapped({ AgentInput: { js: ' ' } }), /AgentInput/)
  assert.throws(() => mapped({ AgentInput: { js: 'type alias', extra: 'Agent' } }), /AgentInput/)
  assert.throws(() => mapped({ AgentInput: 'core::Hidden' }), /core::Hidden/)
  assert.throws(() => mapped({ AgentInput: ['Agent', 'not a Rust item'] }), /not a Rust item/)
  mapped({ AgentInput: { js: 'JS object alias' } })
})

test('partial rows can leave a gap but cannot claim unrelated names', () => {
  const partial = { state: 'partial', open: 'Constructor missing' }
  check({ ...partial, for: { model: 'AgentBuilder::model' } }, { previous: [] })
  assert.throws(() => check({ ...partial, for: { extra: 'Agent' } }, { previous: [] }), /extra/)
})

test('audit exceptions only apply to the old row and must expire on completion', () => {
  const { id } = feature
  const prior = [{ id, state: 'done' }]
  const audit = (current, previous = prior) => checkProgress(current, previous, new Set([id]))
  const partial = [{ id, state: 'partial', open: 'Resolver missing' }]
  audit(partial)
  assert.throws(() => audit(partial, [feature]), /regression/)
  assert.throws(() => audit([feature]), /Remove the audit exception/)
  assert.throws(() => audit([]), /regression/)
})

test('the table counts names once and displays the JavaScript reasons', () => {
  const row = { ...feature, exports: { 'core core/agent': 'Agent AgentInput' },
    for: { ...feature.for, AgentInput: { js: 'JS object alias' } } }
  assert.match(render([row], []), /3\/3 .*AgentInput .*JS object alias/)
})
