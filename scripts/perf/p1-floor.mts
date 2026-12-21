// In-process paired control for the scripted public P1 workloads.
import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import { performance } from 'node:perf_hooks'
import type * as Core from '@alvin0/ai-agent-sdk-core'
import type * as Agent from '@alvin0/ai-agent-sdk-core/agent'
import type * as Tools from '@alvin0/ai-agent-sdk-core/tools'

type SDK = { core: typeof Core; agent: typeof Agent; tools: typeof Tools }
type Lane = 'typescript' | 'native' | 'wasm'
const names = ['agent-3x4', 'agent-stream-3x4', 'team-3', 'team-3-factory', 'program-4'] as const
type Name = typeof names[number]
type Capture = (key: string, value: unknown) => void
type Case = { measure(): unknown; check(output: unknown): void }
type Tool = { name: string; parse?(args: unknown): unknown; execute(args: unknown, context: unknown): unknown }
type Cost = { adapter: number; tools: number; output: number }
type Adapter = { stream(options: unknown): AsyncIterable<Core.StreamChunk> }

// Compile only the shape outside the timed loop. Each call creates all the
// objects and arrays, preserving aliases, undefined fields and frozen state.
// Values are fixtures, never interpolated as executable code.
function materializer(root: unknown): () => unknown {
  const seen = new Map<object, string>()
  const values: unknown[] = []
  const lines: string[] = []
  function node(value: unknown): string {
    if (value === null || typeof value !== 'object') return 'v[' + (values.push(value) - 1) + ']'
    const previous = seen.get(value)
    if (previous) return previous
    const id = 'x' + seen.size
    seen.set(value, id)
    const fields = Object.entries(value).map(([key, child]) => '[' + JSON.stringify(key) + ']:' + node(child))
    const init = Array.isArray(value) ? '[' + value.map(node).join(',') + ']' : '{' + fields.join(',') + '}'
    lines.push('const ' + id + '=' + (Object.isFrozen(value) ? 'Object.freeze(' + init + ')' : init))
    return id
  }
  const result = node(root)
  const make = Function('v', 'return function(){' + lines.join(';') + ';return ' + result + '}')(values) as () => unknown
  assert.deepEqual(make(), root)
  return make
}

function control(samples: Map<string, unknown[]>, cost: Cost) {
  const requests = samples.get('request')!
  const outputs = new Map<string, (() => unknown)[]>()
  for (const [key, rows] of samples) if (key !== 'request') outputs.set(key, rows.map(materializer))
  let adapter: Adapter
  let index = 0
  let port: unknown
  let timed = false
  function output(key: string, i = 0) {
    const start = timed ? performance.now() : 0
    const row = outputs.get(key)![i]!()
    if (timed) cost.output += performance.now() - start
    return row
  }
  class Registry {
    registerAdapter(_: unknown, value: Adapter) { adapter = value; index = 0 }
  }
  class Catalog {
    items = new Map<string, Tool>()
    register(tool: Tool) { this.items.set(tool.name, tool) }
  }
  async function model(i: number) {
    const start = timed ? performance.now() : 0
    const calls = []
    for await (const chunk of adapter.stream(requests[i])) {
      if (chunk.type === 'block-end' && chunk.block.type === 'tool-call') calls.push(chunk.block)
    }
    if (timed) cost.adapter += performance.now() - start
    return calls
  }
  async function turn(tool: Tool, i: number) {
    const calls = await model(i * 2)
    const start = timed ? performance.now() : 0
    for (const call of calls) {
      const args = JSON.parse(call.arguments)
      const value = tool.execute(tool.parse ? tool.parse(args) : args, {})
      if (tool.name === 'program') await value
      else if ((value as {row: number}).row !== args.index) throw Error('Unexpected lookup result')
    }
    if (timed) cost.tools += performance.now() - start
    await model(i * 2 + 1)
  }
  async function* events(key: string) {
    for (let i = 0; i < outputs.get(key)!.length; i++) yield output(key, i)
  }
  const agent = {
    defineTool: (tool: Tool) => tool, ToolRegistry: Catalog,
    defineAgent: (config: { tools: Tool[] }) => ({
      createSession() {
        return {
          async run() { const i = index++; await turn(config.tools[0]!, i); return output('response', i) },
          stream() {
            const i = index++
            const result = turn(config.tools[0]!, i).then(() => output('response', i))
            return Object.assign(events('event' + i), { result })
          },
          async close() {},
        }
      },
    }),
    createManagedAgentTeam({ workerSessionOptionsFactory }: { workerSessionOptionsFactory?: () => unknown }) {
      const roster = output('roster') as unknown[]
      const reports = output('reports') as unknown[]
      return {
        async spawn() { workerSessionOptionsFactory?.(); return roster[index++] },
        async awaitWorker() { const i = index++ - 3; await model(i); return reports[i] },
        async run() { await model(3); return output('response') },
        async dispose() {}, team: { async dispose() {} },
      }
    },
    History: class { append() {} },
    experimentalNestedToolPort: () => port,
    async *runTurn({ tools }: { tools: Catalog }) {
      port = { async call(name: string, args: unknown) {
        return { ok: true, value: tools.items.get(name)!.execute(args, {}), schema: 'unchecked' }
      } }
      await turn(tools.items.get('program')!, 0)
      yield* events('program')
    },
  }
  const core = { ToolCallId: String, ModelAdapter: class {}, ModelRegistry: Registry, createTextMessage: String }
  return { sdk: { core, agent } as unknown as SDK, trace() { timed = true } }
}

export async function floor(load: (lane: Lane) => Promise<SDK>, create: (name: Name, sdk: SDK, capture?: Capture) => Case) {
  // Two distinct ESM graphs so installing WASM cannot replace native.
  registerHooks({ resolve(spec, ctx, next) {
    const resolved = next(spec, ctx)
    if (ctx.parentURL?.endsWith('?floor-wasm') && resolved.url.includes('/packages/core/dist/') &&
        !resolved.url.endsWith('?floor-wasm')) return { ...resolved, url: resolved.url + '?floor-wasm' }
    return resolved
  } })
  const ts = await load('typescript')
  const native = await load('native')
  const wasm = await load('wasm')
  assert.notEqual(native.agent.defineAgent, wasm.agent.defineAgent)
  const rounds = Number(process.env.FLOOR_ROUNDS ?? 40)
  for (const name of names) {
    const samples = new Map<string, unknown[]>()
    const fixture = create(name, ts, (key, value) => {
      if (!samples.has(key)) samples.set(key, [])
      samples.get(key)!.push(value)
    })
    const expected = await fixture.measure()
    fixture.check(expected)
    const phases = { adapter: 0, tools: 0, output: 0 }
    const minimal = control(samples, phases)
    const lanes = [minimal.sdk, ts, native, wasm].map(sdk => create(name, sdk))
    const timings = lanes.map(() => [] as number[])
    for (let r = -4; r < rounds; r++) {
      for (let j = 0; j < 4; j++) {
        const i = (j + r + 4) % 4
        const lane = lanes[i]!
        let output
        const start = performance.now()
        for (let iteration = 0; iteration < 12; iteration++) output = await lane.measure()
        if (r >= 0) timings[i]!.push((performance.now() - start) / 12)
        assert.deepEqual(output, expected)
      }
    }
    minimal.trace()
    for (let i = 0; i < 100; i++) await lanes[0]!.measure()
    console.log(JSON.stringify({ name, timings, phases, sizes: Object.fromEntries([...samples].map(([k,v]) => [k,v.length])) }))
  }
}
