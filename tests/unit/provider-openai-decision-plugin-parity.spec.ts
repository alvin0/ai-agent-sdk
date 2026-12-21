import { readFileSync } from 'node:fs'
import { DecisionAdapter } from '@alvin0/ai-agent-sdk-decision-adapter'
import { openAiDecisionPlugin } from '@alvin0/ai-agent-sdk-provider-openai/decisions'
import { expect, it } from 'vitest'

interface Fixture {
  input: { id?: string; routes?: string[] }
  id: string
  routes: string[]
  frozen: boolean
  calls: unknown[]
}
const fixtures = JSON.parse(readFileSync(
  new URL('../fixtures/parity/provider-openai/decision-plugin.json', import.meta.url), 'utf8',
)) as Fixture[]

it.each(fixtures)('replays Decisions registration for $id', ({ input, ...expected }) => {
  const calls: unknown[] = []
  const plugin = openAiDecisionPlugin({ apiKey: 'fixture', ...input })
  const dispose = plugin.setup({
    registerAdapter(routes, adapter) {
      expect(adapter).toBeInstanceOf(DecisionAdapter)
      calls.push(['register', [...routes], Object.isFrozen(routes)])
      return { dispose() { calls.push(['dispose']) } }
    },
  })
  expect(dispose).toBeTypeOf('function')
  dispose?.()
  expect({
    id: plugin.id, routes: plugin.routes, frozen: Object.isFrozen(plugin) && Object.isFrozen(plugin.routes), calls,
  }).toEqual(expected)
})
