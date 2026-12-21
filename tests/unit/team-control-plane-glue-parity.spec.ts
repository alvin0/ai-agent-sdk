import { expect, it } from 'vitest'
import { AgentTeam } from '../../packages/core/src/agent/team/team.ts'
import type { TeamSessionPort } from '../../packages/core/src/agent/team/contracts.ts'
import recorded from '../fixtures/parity/team/control-plane-glue.json'

it('replays local delivery, subscription release, and detachment', async () => {
  const delivery: string[][] = []
  const session = (id: string): TeamSessionPort => ({
    definition: { id }, conversationId: id, isRunning: false,
    inject(message) {
      delivery.push(message.content.flatMap(block => block.type === 'text' ? [block.text] : []))
      return delivery.length
    },
    whenIdle: async () => {}, runPending: async () => {},
  })
  const hook: string[] = [], events: string[] = []
  const team = new AgentTeam({ id: 'control-plane', onEvent: event => hook.push(event.type) })
  const unsubscribe = team.subscribe(event => events.push(event.type))
  team.attach(session('lead'), { role: 'lead' })
  team.attach(session('worker'))
  const receipt = await team.sendMessage({ from: 'lead', target: 'worker', delivery: 'quiet', message: 'check' })
  unsubscribe()
  unsubscribe()
  team.recordOutcome('worker', { kind: 'completed', text: 'found' })
  const roster = team.members().map(member => [member.name, member.status])
  team.detach('worker')
  const remaining = team.members().map(member => member.name)
  await team.dispose()
  const delivered = delivery.map(parts => parts.map(text => text.replaceAll(receipt.messageId, '<message-id>')))
  const actual = { hook, events, delivery: delivered, status: receipt.status, roster, remaining }
  expect(actual).toEqual(recorded)
})
