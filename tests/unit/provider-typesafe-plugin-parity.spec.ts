import { expect, it } from 'vitest'
import { DecisionAdapter } from '@alvin0/ai-agent-sdk-decision-adapter'
import { typesafePlugin } from '@alvin0/ai-agent-sdk-provider-typesafe'
import fixtures from '../fixtures/parity/decision/typesafe-plugin.json'

it('replays TypeSafe plugin identity, routes and registration', () => {
  for (const fixture of fixtures) {
    const plugin = typesafePlugin({ apiKey: 'fixture', ...fixture.input })
    expect(plugin.id).toBe(fixture.id)
    expect(plugin.routes).toEqual(fixture.routes)
    expect(Object.isFrozen(plugin.routes)).toBe(true)
    let active = false
    const dispose = plugin.setup({
      registerAdapter(routes, adapter) {
        expect(routes).toEqual(fixture.routes)
        expect(adapter).toBeInstanceOf(DecisionAdapter)
        active = true
        return { dispose() { active = false } }
      },
    })
    expect(active).toBe(true)
    dispose?.()
    expect(active).toBe(false)
  }
})
