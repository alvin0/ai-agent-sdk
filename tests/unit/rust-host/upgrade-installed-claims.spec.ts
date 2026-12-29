import { expect, it } from 'vitest'
import { createAgentRuntime, ModelAdapter, type StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'

class Adapter extends ModelAdapter {
  async *stream(): AsyncIterable<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
}

function provider(id: string, events: string[], fail = false) {
  const routes = [id, id + '-alias']
  return defineModelProviderPlugin({
    id, displayName: id, routes,
    setup(registrar) {
      events.push('setup-' + id)
      let returned = false
      const adapter = new Adapter()
      adapter.providerInfo = route => {
        events.push('info-' + route)
        return { id: returned && fail ? 'changed' : route, name: route }
      }
      registrar.registerAdapter(adapter)
      returned = true
      return () => { events.push('cleanup-' + id) }
    },
  })
}

it('checks metadata before publishing and rolls back the failed generation first', async () => {
  const log: string[] = []
  const providers = [provider('one', log), provider('two', log, true), provider('three', log)]
  await expect(createAgentRuntime({ providers })).rejects.toMatchObject({ name: 'AgentRuntimeConstructionError' })
  expect(log).toEqual([
    'setup-one', 'info-one', 'info-one-alias', 'info-one', 'info-one-alias',
    'setup-two', 'info-two', 'info-two-alias', 'info-two', 'cleanup-two', 'cleanup-one',
  ])
})

it('falls back to staged validation when setup revokes the full grant and replaces a partial claim', async () => {
  const log: string[] = []
  const plugin = defineModelProviderPlugin({
    id: 'multi', displayName: 'Multi', routes: ['a', 'b'],
    setup(registrar) {
      const adapter = new Adapter()
      adapter.providerInfo = route => { log.push(route); return { id: route, name: route } }
      const drop = registrar.registerAdapter(adapter)
      drop()
      const next = registrar.registerAdapter(adapter, ['a'])
      next.replace(['b', 'a'])
      return () => { log.push('released') }
    },
  })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  await runtime.close()
  expect(log).toEqual(['a', 'b', 'a', 'b', 'a', 'b', 'a', 'released'])
})
