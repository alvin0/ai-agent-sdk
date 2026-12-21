// Offline phase diagnostics. One process per lane. See docs/perf/arch17-setup-profile.md.
import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { createRequire, registerHooks } from 'node:module'
import { resolve } from 'node:path'
import { nativePlatform, runtimePackage, workspace } from '../rust-build/common.mts'

const [lane, mode, output, only] = process.argv.slice(2)
assert(['ts', 'native', 'wasm'].includes(lane))
assert(['time', 'context', 'cpu', 'imports', 'probes', 'check'].includes(mode))
const root = lane === 'ts' ? '/tmp/sdk-baseline-65bdc1d' : workspace
const load = (pkg, file = 'index.js') => import(resolve(root, 'packages', pkg, 'dist', file))
const imports = {}
let counting
if (mode === 'imports') {
  assert.equal(lane, 'wasm')
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(target, [module, namespaces]) {
      for (const ns of Object.values(namespaces)) {
        for (const [key, fn] of Object.entries(ns)) {
          if (typeof fn !== 'function') continue
          const name = key.replace(/_[0-9a-f]{16}$/, '')
          ns[key] = function (...args) {
            if (counting) counting[name] = (counting[name] ?? 0) + 1
            return Reflect.apply(fn, this, args)
          }
        }
      }
      return new target(module, namespaces)
    },
  })
}
const runtimes = []
if (lane !== 'ts') registerHooks({
  resolve(specifier, context, next) {
    const result = next(specifier, context)
    if (specifier.startsWith('@alvin0/ai-agent-sdk-')) result.url = result.url.replace('/dist-node/', '/dist/')
    return result
  },
})
if (lane !== 'ts') {
  const addon = lane === 'native' && createRequire(import.meta.url)(
    resolve(workspace, 'rust/npm', nativePlatform().suffix, 'sdk.node'))
  for (const pkg of ['core', 'protocol-openai-chat-completions', 'protocol-responses']) {
    const runtime = await load(pkg, 'internal/rust-runtime/index.js')
    const stage = runtimePackage(pkg).wasmStage
    const binding = addon || await import(resolve(stage, 'sdk.js'))
    if (!addon) binding.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
    runtime.installRustRuntime(lane, binding, lane === 'wasm')
    runtimes.push(runtime)
  }
}
const core = await load('core')
const agent = await load('core', 'agent.js')
const copilot = await load('provider-copilot')
for (const runtime of runtimes) assert.equal(runtime.rustRuntimeBackend(), lane)

const clock = () => mode === 'check' ? 0 : Number(process.hrtime.bigint()) / 1000
const intervals = []
let started, phase, warm
function begin(name) {
  phase = name
  if (mode === 'imports' && !warm) counting = imports[name] ??= {}
  started = clock()
}
function end(n = 1) {
  const stop = clock()
  counting = undefined
  if (!warm) intervals.push([phase, started, stop, n])
}
const message = () => core.createTextMessage('Check the rows.')
const read = () => ({
  name: 'read', description: 'Read a row', parameters: { type: 'object' },
  execute(args) { return { row: args.row } },
})
const offline = async () => { throw new Error('Unexpected fetch during construction') }
function store() {
  const inner = copilot.memoryCopilotCredentialStore({
    version: 1, github: { token: 'ghu_headerPropertyTestLongLivedUserToken', scope: 'read:user' },
    clientId: 'Iv1.header-property-test',
  })
  let reads = 0
  return { ...inner, read(options) { reads++; return inner.read(options) } }
}
const phases = {
  message: [() => null, message, v => assert.equal(v.role, 'user')],
  append: [() => [new agent.History(), { kind: 'user', message: message() }],
    ([history, event]) => history.append(event), v => assert.equal(v.seq, 1)],
  registry: [() => null, () => new core.ModelRegistry(), v => assert(v instanceof core.ModelRegistry)],
  register: [() => new core.ModelRegistry(), registry => {
    registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
      async *stream() { throw new Error('Unexpected stream') }
    }())
    return registry
  }, v => assert(v instanceof core.ModelRegistry)],
  define: [read, definition => agent.defineTool(definition), v => assert.equal(v.name, 'read')],
}
// In the CPU run, mark the same setup calls inside the 1,600 complete turns.
// Keep these windows distinct from the synchronous microbenchmarks.
const inTurn = mode === 'context' || mode === 'cpu'
function markSetup(name) {
  begin(mode === 'context' ? name : 'turn-' + name)
}
async function program() {
  const tools = new agent.ToolRegistry()
  if (inTurn) markSetup('define')
  const definition = agent.defineTool(read())
  if (inTurn) end()
  tools.register(definition)
  const replies = []
  tools.register(agent.defineTool({
    name: 'program', description: 'Read four rows', parameters: { type: 'object' },
    async execute(_, context) {
      end()
      const port = agent.experimentalNestedToolPort(context)
      for (let row = 0; row < 4; row++) replies.push(await port.call('read', { row }))
      return { rows: replies.length }
    },
  }))
  if (inTurn) markSetup('registry')
  const registry = new core.ModelRegistry()
  if (inTurn) end()
  let calls = 0
  if (inTurn) markSetup('register')
  registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
    async *stream() {
      calls++
      if (calls > 1) yield { type: 'text-delta', index: 0, text: 'Four rows checked.' }
      yield { type: 'block-end', index: 0, block: calls === 1
        ? { type: 'tool-call', id: core.ToolCallId('program-1'), name: 'program', arguments: '{}' }
        : { type: 'text', text: 'Four rows checked.' } }
      yield { type: 'usage', usage: { inputTokens: 120, outputTokens: 30, totalTokens: 150 } }
      yield { type: 'finish', reason: { kind: calls === 1 ? 'tool-calls' : 'stop' } }
    }
  }())
  if (inTurn) end()
  const history = new agent.History()
  if (inTurn) markSetup('message')
  const first = message()
  if (inTurn) {
    end()
    markSetup('append')
  }
  history.append({ kind: 'user', message: first })
  if (inTurn) end()
  for await (const event of agent.runTurn({
    config: { provider: 'benchmark', model: 'gpt-6-luna' }, registry, history, tools,
    experimentalPrograms: [{ tool: 'program', allow: ['read'], maxCalls: 4, exposure: 'code-only' }],
  })) {
    if (event.type === 'tool-call') begin('launch')
    if (event.type === 'turn-end') {
      assert.equal(event.outcome.text, 'Four rows checked.')
      assert.deepEqual(replies.map(r => r.value.row), [0, 1, 2, 3])
      return
    }
  }
  assert.fail('Missing turn-end')
}
const small = ['imports', 'probes', 'check'].includes(mode)
for (const name of [...Object.keys(phases), 'p23', 'launch']) {
  if (mode === 'context') {
    if (name !== 'launch') continue
    for (let round = -160; round < 240; round++) {
      warm = round < 0
      await program()
    }
    break
  }
  if (only && name !== only) continue
  const bulk = name in phases
  const size = bulk ? 32 : 1
  const rounds = mode === 'check' ? 1 : small ? (bulk ? 2 : 8) : mode === 'cpu'
    ? (bulk ? 224 : name === 'launch' ? 1600 : 640) : (bulk ? 48 : 160)
  for (let round = -(small ? 1 : bulk ? 12 : 64); round < rounds; round++) {
    warm = round < 0
    if (bulk) {
      const [prepare, run, check] = phases[name]
      const inputs = Array.from({ length: size }, prepare)
      const results = new Array(size)
      begin(name)
      for (let i = 0; i < size; i++) results[i] = run(inputs[i])
      end(size)
      for (const v of results) check(v)
    } else if (name === 'p23') {
      begin('store')
      const authStore = store()
      end()
      begin('adapter')
      const adapter = copilot.copilotAdapter({ authStore, fetch: (...args) => offline(...args) })
      end()
      assert.equal(typeof adapter.stream, 'function')
    } else await program()
  }
}
for (const runtime of runtimes) assert.equal(runtime.rustRuntimeBackend(), lane)
writeFileSync(output, JSON.stringify({ pid: process.pid, lane, mode, intervals, imports }))
