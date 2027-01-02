import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  createAgentRuntime, failoverProviderPlugin, ModelAdapter, ModelError, ModelRegistry, ReasoningEffortId, withFailover,
  defaultShouldFailover, defaultFailoverCooldownMs, FAILOVER_POLICY, normalizeModelFailure,
  type GenerateOptions, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'

const file = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'failover_catalog.json')

function model(trace: string[], state: string) {
  return new class extends ModelAdapter {
    override async listModels(provider: string) {
      trace.push('list ' + provider)
      if (state === 'error') throw new ModelError('offline', 'SERVER')
      if (state === 'empty') return []
      return [{ provider, id: 'm', name: 'listed', maxOutputTokens: 32 }]
    }
    override async resolveModel(provider: string, id: string) {
      trace.push('resolve ' + provider + '/' + id)
      if (state === 'error') throw new ModelError('unknown ' + provider, 'SERVER')
      const info = { provider, id, name: 'resolved ' + id, maxOutputTokens: 12, defaultMaxTokens: 8 }
      if (id !== 'wire') return info
      const efforts = [{ id: ReasoningEffortId('steady'), name: 'Steady' }]
      return { ...info, reasoning: { efforts } }
    }
    override async *stream(request: GenerateOptions): AsyncGenerator<StreamChunk> {
      trace.push('stream ' + request.provider + '/' + request.model)
      if (request.reasoningEffort !== undefined) trace.push('effort ' + request.reasoningEffort)
      yield { type: 'text-delta', index: 0, text: 'ok' }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }()
}

async function discovery(state: string) {
  const trace: string[] = []
  const adapter = withFailover([
    { adapter: model(trace, 'error'), provider: 'a' },
    { adapter: model(trace, state), provider: 'b', model: 'private' },
    { adapter: model(trace, state === 'empty' ? 'ok' : state), provider: 'c' },
  ])
  const controller = new AbortController()
  if (state === 'cancel') controller.abort()
  const list = await adapter.listModels('public', controller.signal).catch((error: Error) => error.message)
  const resolved = await adapter.resolveModel('public', 'alias', controller.signal)
    .catch((error: Error) => error.message)
  return { state, list, resolved, trace }
}

function policy() {
  const rows = ['SERVER', 'AUTH', 'ABORTED', 'INVALID_REQUEST', 'RATE_LIMIT', 'QUOTA'].map(code => {
    const failure = normalizeModelFailure(new ModelError('x', code))
    return [code, defaultShouldFailover(failure), defaultFailoverCooldownMs(failure)]
  })
  const alias = withFailover([{ adapter: model([], 'ok'), provider: 'a', id: 'slot' }], { displayName: 'Pool' })
  return { rows, defaults: FAILOVER_POLICY, provider: alias.providerInfo('public') }
}

async function metadata() {
  const alias = withFailover([{ provider: 'inner', adapter: model([], 'ok'), model: 'wire' }])
  const rows = []
  for (const options of [{}, { defaults: { contextWindow: 900 } }, { maxCatalogBytes: 30 }]) {
    const registry = new ModelRegistry(options)
    registry.registerAdapter(['route'], alias)
    try {
      rows.push(await registry.resolveModelInfo('route', 'alias'))
    } catch (error) {
      if (!(error instanceof ModelError)) throw error
      rows.push([error.code, error.message])
    }
  }
  return rows
}

async function cleanup() {
  const trace: string[] = []
  function member(id: string) {
    return defineModelProviderPlugin({
      id, displayName: id, routes: ['private'],
      setup(registrar) {
        registrar.registerAdapter(model(trace, 'ok'))
        return () => {
          trace.push(id)
          if (id === 'a') throw new Error('no cleanup')
        }
      },
    })
  }
  const pool = failoverProviderPlugin({ id: 'pool', members: [{ plugin: member('a') }, { plugin: member('b') }] })
  const runtime = await createAgentRuntime({ providers: [pool] })
  const reports = await Promise.all([runtime.close(), runtime.close()])
  const results = reports.map(report => report.components.map(({ kind, id, status, error }) => ({
    kind, id, status, error: error !== undefined,
  })))
  return { trace, results }
}

async function plugin() {
  const trace: string[] = []
  function member(id: string, state: string) {
    return defineModelProviderPlugin({
      id, displayName: id, routes: ['private'],
      setup(registrar) {
        trace.push('setup ' + id)
        registrar.registerAdapter(model(trace, state))
        return () => { trace.push('drop ' + id) }
      },
    })
  }
  const route = failoverProviderPlugin({
    id: 'pool', displayName: 'Pool', defaultModel: 'alias',
    members: [{ plugin: member('first', 'error') }, { plugin: member('second', 'ok'), model: 'pinned' }],
  })
  const runtime = await createAgentRuntime({ providers: [route] })
  try {
    const agent = runtime.agent({ id: 'a', instructions: 'go', compaction: false, maxTurns: 1 })
    const result = await agent.createSession().run('go')
    return { routes: runtime.providers().map(p => p.route), model: route.defaultModel, text: result.text, trace }
  } finally { await runtime.close() }
}

async function override() {
  const trace: string[] = []
  function member(id: string, preferred?: string) {
    return defineModelProviderPlugin({
      id, displayName: id, routes: [id],
      ...(preferred ? { defaultModel: { provider: id, id: preferred } } : {}),
      setup(registrar) { registrar.registerAdapter(model(trace, 'ok')) },
    })
  }
  const runtime = await createAgentRuntime({
    providers: [member('a', 'one'), member('b', 'two'), member('c')],
  })
  try {
    const agent = runtime.agent({
      id: 'a', instructions: 'go', effort: 'steady', model: { provider: 'a' }, compaction: false,
    })
    const session = agent.createSession()
    const runs = []
    for (const provider of ['b', 'c', 'a']) {
      try { runs.push((await session.run('go', { model: { provider } })).text) }
      catch (error) { runs.push((error as Error).message) }
    }
    return { trace, runs }
  } finally { await runtime.close() }
}

it('keeps member routes private and rebinds the first non-empty catalog and resolved model', async () => {
  const cases = []
  for (const state of ['ok', 'empty', 'error', 'cancel']) cases.push(await discovery(state))
  const rows = {
    cases, policy: policy(), metadata: await metadata(), plugin: await plugin(),
    override: await override(), cleanup: await cleanup(),
  }
  expect(rows).toEqual(JSON.parse(readFileSync(file, 'utf8')))
})
