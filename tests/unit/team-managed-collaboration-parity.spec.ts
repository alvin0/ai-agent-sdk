import { expect, it } from 'vitest'
import recorded from '../fixtures/parity/team/managed-collaboration-glue.json'
import { CollaborationAdapter, execute, managed } from './collaboration-support.ts'

it('replays peer acceptance, wake delivery and the shared pair credit limit', async () => {
  const adapter = new CollaborationAdapter()
  const team = managed(adapter, { collaboration: { maxPeerTurnsPerPair: 1 } })
  for (const name of ['alice', 'bob']) {
    await team.spawn({ name, task: 'Read the source' })
    await team.awaitWorker(name)
  }
  const { target, status, delivery } = await execute(team, 'alice', 'send_message',
    { target: 'bob', message: 'Check reference' }) as { target: string; status: string; delivery: string }
  await team.collaboration!.whenMembersIdle()
  const capped = await Promise.resolve(
    execute(team, 'bob', 'send_message', { target: 'alice', message: 'Check again' }),
  ).then(() => null, (error: { code: string; message: string }) => ({ code: error.code, message: error.message }))
  const peerMessages = team.team.messages()
    .filter(message => message.delivery === 'wakeup' && ['alice', 'bob'].includes(message.sender))
    .map(({ sender, target, delivery }) => ({ sender, target, delivery }))
  const actual = { sent: { target, status, delivery }, capped, peerMessages, bobTurns: adapter.rounds.get('bob') }
  expect(actual).toEqual(recorded)
})
