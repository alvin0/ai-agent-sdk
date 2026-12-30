import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { ModelAdapter, ModelRegistry, type StreamChunk, type ModelProviderPlugin } from '@alvin0/ai-agent-sdk-core'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'),
  'plugin_registry.json')
class Echo extends ModelAdapter {
  async *stream(): AsyncIterable<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
}

function attempt(action: () => unknown) {
  try { action(); return null } catch (error) {
    const { code, message, pluginId } = error as { code: string, message: string, pluginId?: string }
    return { code, message, ...pluginId && { pluginId } }
  }
}

function publish(registry: ModelRegistry, effects: unknown[]) {
  const plugin: ModelProviderPlugin = {
    id: 'example', family: 'offline', displayName: 'Example',
    setup(stage) {
      effects.push('setup')
      const model = new Echo()
      const first = stage.registerAdapter(['a'], model)
      const second = stage.registerAdapter(['b'], model)
      first()
      second.replace(['a', 'c'])
      effects.push(attempt(() => first.replace(['z'])))
      return () => effects.push('cleanup')
    },
  }
  const dispose = registry.install(plugin)
  const providers = registry.listProviders()
  const duplicate = attempt(() => registry.install(plugin))
  dispose()
  dispose()
  return { providers, duplicate }
}

function failures(registry: ModelRegistry, effects: unknown[]) {
  const setup = () => { effects.push('unexpected setup') }
  const check = (id: string, displayName: string, family?: string) =>
    attempt(() => registry.install({ id, displayName, setup, ...family && { family } }))
  const invalid = [check(' bad', 'Label'), check('x', '  '), check('x', 'X', 'bad ')]
  const conflict = attempt(() => registry.install({
    id: 'bad', displayName: 'Bad',
    setup(stage) {
      stage.registerAdapter(['a'], new Echo())
      stage.registerAdapter(['a'], new Echo())
    },
  }))
  const rollback = attempt(() => registry.install({
    id: 'rollback', displayName: 'Rollback',
    setup(stage) {
      stage.registerAdapter(['first', 'live'], new Echo())
      registry.registerAdapter(['live'], new Echo())
      return () => effects.push('rollback')
    },
  }))
  const cleanup = registry.install({
    id: 'cleanup', displayName: 'Cleanup',
    setup(stage) {
      stage.registerAdapter(['last'], new Echo())
      return () => { effects.push('failing cleanup'); throw new Error('offline') }
    },
  })
  return { invalid, conflict, rollback, release: attempt(cleanup), repeated: attempt(cleanup) }
}

it('compares setup, publication, reentrant validation, rollback and cleanup order', () => {
  const registry = new ModelRegistry()
  const effects: unknown[] = []
  registry.onAdaptersUpdated(() => effects.push(registry.listProviders().map(entry => entry.id)))
  const report = { ...publish(registry, effects), ...failures(registry, effects),
    effects, retained: registry.listProviders() }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
