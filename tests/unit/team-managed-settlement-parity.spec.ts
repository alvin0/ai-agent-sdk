import { expect, it } from 'vitest'
import recorded from '../fixtures/parity/team/settlement-delivery.json'
import { ManagedSettlements } from '../../packages/core/src/agent/team/managed-settlements.ts'
import { registerTeamObservation } from '../../packages/core/src/agent/team/team-observation-internal.ts'
import { registerTeamInternals } from '../../packages/core/src/agent/team/team-internal.ts'

async function delivery(refuseMailbox: boolean) {
  const trace: unknown[] = []
  const worker = { request: { name: 'w' }, status: 'completed', leadDriven: true }
  const lead = {
    isRunning: false,
    inject: (message: { content: { text: string }[] }) => { trace.push(['inject', message.content[0]?.text]) },
  }
  const team = {
    subscribe: () => () => { trace.push(['unsubscribe']) },
    releaseSlot: (name: string) => { trace.push(['release', name]) },
    takeResults: (_recipient: string, names: string[]) =>
      names.map(name => ({ worker: name, status: 'completed', text: 'finding' })),
    sendMessage: async ({ from, target, message, delivery }: Record<string, string>) => {
      trace.push(['send', from, target, delivery, message])
      if (refuseMailbox) throw Error('mailbox refused')
    },
    wake: (name: string, reason: string) => { trace.push(['wake', name, reason]) },
    messageByteLimit: 65_536,
    members: () => [],
  }
  registerTeamInternals(team, team as never)
  registerTeamObservation(team, {
    bindProgress: () => undefined,
    record: (event: { delivery: string; workers: string[] }) => {
      trace.push(['publish', event.delivery, event.workers])
    },
  } as never)
  const state = new ManagedSettlements({
    team, lead: () => lead, workers: new Map([['w', worker]]), leadName: 'lead',
    signal: new AbortController().signal, options: {}, joining: () => false, invocationSignal: () => undefined,
  } as never)
  await state.notify(worker as never)
  await state.whenFlushed()
  const result = { refuseMailbox, trace, revision: state.deliveredRevision, hasPending: state.hasPending }
  state.dispose()
  return result
}

it('replays settlement delivery and the mailbox refusal fallback', async () => {
  const actual = [await delivery(false), await delivery(true)]
  expect(actual).toEqual(recorded)
})
