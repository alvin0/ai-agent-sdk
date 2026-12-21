import recorded from '../fixtures/parity/team/work-glue.json'
import { expect, it } from 'vitest'
import { TeamWork } from '../../packages/core/src/agent/team/team-work.ts'

async function workRecording() {
  const trace: string[] = []
  const cleanupError = { message: 'cancel failed' }
  const reason = { message: 'dispose now' }
  const work = new TeamWork({
    id: 'recorded', disposeTimeoutMs: 1000, operationTimeoutMs: undefined,
    localMembers: () => [{ name: 'local' }] as never,
    remoteMembers: () => [{ name: 'remote' }] as never,
    async cancelMember(name, why) {
      trace.push(name)
      if (why === reason) trace.push('same reason')
      if (name === 'remote') throw cleanupError
    },
    clear() { trace.push('clear') },
    emit() {},
    async observeAgentEvent() {},
  })
  const disposal = work.dispose(reason)
  const shared = work.dispose({}) === disposal
  const error = await disposal.then(() => undefined, failure => failure as { code: string; message: string; cause: unknown })
  return { trace, shared, reasonIdentity: work.signal.reason === reason,
    causeIdentity: error?.cause === cleanupError, code: error?.code, message: error?.message }
}

it('replays disposal of both members, retaining the first failure and the shared promise', async () => {
  const actual = await workRecording()
  expect(actual).toEqual(recorded)
})
