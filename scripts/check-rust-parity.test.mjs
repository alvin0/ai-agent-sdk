import assert from 'node:assert/strict'
import test from 'node:test'
import { checkProgress, render, validate } from './rust-parity/matrix.mjs'

const feature = {
  id: 'answers', area: 'agent', title: 'Get an answer', state: 'done',
  exports: { core: 'Agent AgentInput' }, fields: { 'core:AgentInput': 'model' },
  for: { Agent: 'Agent', AgentInput: ['AgentBuilder', 'AgentDefinition'], 'AgentInput.model': 'AgentBuilder::model' },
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
  assert.throws(() => check({ for: { Agent: 'Agent', 'AgentInput.model': 'AgentBuilder::model' } }), /AgentInput/)
  assert.throws(() => mapped({ 'AgentInput.model': 'AgentBuilder' }), /model/)
  assert.throws(() => mapped({ 'AgentInput.model': ['AgentBuilder::model', 'Agent'] }), /model/)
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
  check({ ...partial, for: { 'AgentInput.model': 'AgentBuilder::model' } }, { previous: [] })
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

import { checkMigrations } from './rust-parity/migrations.mjs'

test('a migrated module needs a neutral destination, executable comparisons and a real change', () => {
  const modules = ['core/agent/team_helpers/board.rs']
  const previous = [{ kind: 'business', modules }]
  const evidence = {
    items: ['team/board.rs#Board'], fixtures: ['upgrade-team-board'],
    removed: 'Task edits moved into the board.',
  }
  const row = { kind: 'runtime', modules, audited: true, evidence }
  const check = (data, changed = true) => checkMigrations(previous, [{ ...row, evidence: data }], {
    changed: () => changed, prior: sha => sha === '223ad99f', fixtures: new Set(['upgrade-team-board']),
  })
  check(evidence)
  assert.throws(() => check(null), /evidence/)
  assert.throws(() => check({ ...evidence, removed: '' }), /removed/)
  assert.throws(() => check({ ...evidence, items: ['js_glue/agent.rs#Board'] }), /core item/)
  assert.throws(() => check({ ...evidence, items: ['team/board.rs#Nonexistent'] }), /core item/)
  assert.throws(() => check({ ...evidence, fixtures: ['absent'] }), /comparison/)
  assert.throws(() => check(evidence, false), /unchanged/)
  assert.throws(() => check({ ...evidence, unchanged: 'fake' }, false), /unchanged/)
  check({ ...evidence, unchanged: '223ad99f' }, false)
})

function boardProof(option, added = [option]) {
  const owner = 'core/agent:ManagedAgentTeamOptions'
  const fixtures = ['added-team-channels']
  const row = { ...feature, exports: {}, fields: { [owner]: option }, fixtures, added,
    for: { ['ManagedAgentTeamOptions.' + option]: 'Team::board' } }
  const entry = { ...glue[0], evidence: { fixtures }, added }
  const data = { ...inventory, fixtures: new Set(fixtures), api: [owner + '.' + option] }
  return { row, entry, data }
}

test('added evidence can cite a public team option absent in 0.1.19', () => {
  const { row, entry, data } = boardProof('messageBoard')
  validate([row], [entry], data)
})

test('added evidence cannot replace comparisons of existing options or borrow an unrelated field', () => {
  const { row, entry, data } = boardProof('collaboration')
  assert.throws(() => validate([row], [entry], data), /0\.1\.19/)
  assert.throws(() => validate([{ ...row, added: ['messageBoard'] }], glue, data), /messageBoard/)
  const current = boardProof('messageBoard')
  assert.throws(() => validate([{ ...current.row, added: [] }], glue, current.data), /added/)
  assert.throws(() => validate([current.row], [entry], current.data), /collaboration/)
  assert.throws(() => validate([current.row], [{ ...entry, added: ['memory'] }], current.data), /memory/)
})

test('migrations accept only the added fields verified for their fixture', () => {
  const { row, entry, data } = boardProof('messageBoard')
  const added = validate([row], [entry], data)
  const evidence = { ...entry.evidence, items: ['team/board.rs#Board'], removed: 'Board operations moved.' }
  const migrate = names => checkMigrations([{ ...entry, kind: 'business' }], [
    { ...entry, added: names, evidence, audited: true },
  ], { added, fixtures: data.fixtures, changed: () => true })
  migrate(['messageBoard'])
  assert.throws(() => migrate(['collaboration']), /0\.1\.19/)
  assert.throws(() => migrate(['memory']), /memory/)
  assert.throws(() => migrate(undefined), /added/)
})

for (const [gate, item] of [
  ['function', 'provider_http/stream.rs#reading'],
  ['impl block', 'a2a/capacity.rs#change'],
  ['module', 'provider_http/call/exchange/binding.rs#Work'],
]) {
  test(`migration evidence rejects a JS-only ${gate} even alongside a shared rule`, () => {
    const modules = ['core/agent/team_helpers/board.rs']
    const evidence = {
      items: ['team/board.rs#Board', item], fixtures: ['upgrade-team-board'], removed: 'Moved into the board.',
    }
    const target = { kind: 'runtime', modules, audited: true, evidence }
    const git = { changed: () => true, fixtures: new Set(evidence.fixtures) }
    assert.throws(() => checkMigrations([{ kind: 'business', modules }], [target], git), /core item/)
  })
}

test('track methods and parameter objects by owner, including reexports, symbol keys and aliased inputs', async () => {
  const { declarations } = await import('./rust-parity/declarations.mjs')
  const api = new Set(declarations())
  for (const item of [
    'core/agent:AgentTeam.followup', 'core/agent:TeamPort.attach', 'core:RuntimeAgentRunHandle.asyncIterator',
    'core/agent:SendAgentMessageRequest.delivery', 'core/agent:AgentDefinition.id',
    'core/agent:ManagedAgentRole.name', 'core/agent:ActionFusionStep.accept',
    'core/agent:ToolDefinition.name', 'core/agent:TurnHooks.beforeStep',
  ]) assert.ok(api.has(item), item)
  assert.ok(!api.has('core/agent:SendAgentMessageResult.messageId'))
  assert.ok(!api.has('core/agent:AgentTeamEvent.type'))
  assert.ok(!api.has('core/agent:AgentTeam.ownRemoteTask'))
  assert.ok(![...api].some(item => item.includes('__@')))
})

test('a method and a setting with the same spelling each require a qualified counterpart', () => {
  const keys = { fields: { 'core:Agent core:AgentInput': 'model' } }
  const data = { api: [...inventory.api, 'core:Agent.model'] }
  assert.throws(() => check(keys, data), /model/)
  const mapping = { Agent: 'Agent', AgentInput: 'AgentDefinition', 'AgentInput.model': 'AgentBuilder::model' }
  assert.throws(() => check({ ...keys, for: mapping }, data), /Agent\.model/)
  assert.throws(() => check({ ...keys, for: { ...mapping, 'Agent.model': { js: 'Not needed' } } }, data), /reason/)
  check({ ...keys, for: { ...mapping, 'Agent.model': 'Agent::model' } }, data)
})


test('the owner audit can reopen only newly discovered gaps and only against the unqualified inventory', () => {
  const legacy = [{ ...feature, for: { Agent: 'Agent', AgentInput: 'AgentBuilder', model: 'AgentBuilder::model' } }]
  const missing = { ...feature, fields: { ...feature.fields, 'core:Agent': 'finish' }, state: 'partial',
    open: 'Expose Agent.finish in the SDK.' }
  checkProgress([missing], legacy)
  assert.throws(() => checkProgress([{ ...missing, open: 'later' }], legacy), /regression/)
  assert.throws(() => checkProgress([{ ...missing, for: {} }], legacy), /regression/)
  assert.throws(() => checkProgress([missing], [feature]), /regression/)
})

// The evidence index must distinguish a host use from a binding-only helper or a test.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { sharedItem } from './rust-parity/core-items.mjs'

test('binding evidence needs a production use independent of the binding', t => {
  const tree = mkdtempSync('.parity-evidence-')
  t.after(() => rmSync(tree, { recursive: true, force: true }))
  const root = join(tree, 'core/src')
  const host = join(tree, 'host/src')
  for (const dir of [root, host, join(root, 'js_glue')]) mkdirSync(dir, { recursive: true })
  writeFileSync(join(root, 'lib.rs'), 'mod rule; #[cfg(feature="js-glue")] mod js_glue; #[cfg(test)] mod tests;')
  writeFileSync(join(root, 'js_glue/mod.rs'), 'fn invoke() { lone(); ready(); local(); }')
  writeFileSync(join(root, 'tests.rs'), 'fn test_it() { lone(); }')
  const rule = join(root, 'rule.rs')
  writeFileSync(rule, `
    pub fn lone() {}
    pub fn ready() {}
    pub fn local() {}
    pub fn execute() { local(); }
    #[cfg(test)] mod checks { fn try_it() { lone(); } }
    #[cfg(feature="js-glue")] fn callback() { lone(); }
    #[test] fn proof() { lone(); }
    // lone()
  `)
  writeFileSync(join(host, 'lib.rs'), 'fn execute() { ready(); let _ = "lone()"; }')
  assert.equal(sharedItem(root, rule, 'ready'), true)
  assert.equal(sharedItem(root, rule, 'local'), true)
  assert.equal(sharedItem(root, rule, 'lone'), false)
})
