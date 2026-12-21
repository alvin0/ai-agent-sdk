import { dispatchRemote } from '../../../../packages/core/src/agent/team/team-remote.ts'
import type { RemoteMemberRuntime } from '../../../../packages/core/src/agent/team/team-runtime-types.ts'
import type { LinkedAgentResult } from '../../../../packages/core/src/agent/team/types.ts'
import { deferred } from '../../../../packages/core/src/internal/rust-host/executor.ts'

interface RemoteReplay {
  steps: { index: number; outcome: string }[]
  trace: string[]
  replies: string[]
  outcome: RemoteMemberRuntime['outcome']
  error: string | null
}

export async function replayRemote(seed: number): Promise<RemoteReplay> {
  let bits = seed
  const steps = Array.from({ length: 8 }, (_, index) => {
    bits = (Math.imul(bits, 1664525) + 1013904223) >>> 0
    return { index, outcome: ['success', 'failure', 'abort', 'oversize'][(bits >>> 20) % 4]! }
  })
  const lifecycle = new AbortController()
  const controllers = steps.map(() => new AbortController())
  const trace: string[] = []
  const start = deferred<void>()
  const release = deferred<void>()
  const member: RemoteMemberRuntime = {
    kind: 'remote', role: 'peer', name: 'worker', tail: Promise.resolve(), pending: 0,
    controllers: new Set(), error: undefined,
    transport: {
      protocol: 'fixture', agentId: 'worker',
      async send(input) {
        const index = Number(input.messageId)
        trace.push(`send:${index}`)
        const { outcome } = steps[index]!
        if (index === 0) { start.resolve(); await release.promise }
        if (outcome === 'failure') throw new Error('transport rejected')
        return { kind: 'message', succeeded: true, contextId: input.messageId,
          text: outcome === 'oversize' ? 'x'.repeat(256) : 'response' } as LinkedAgentResult
      },
    },
  }
  const results = Promise.all(steps.map(({ index }) => {
    const signal = controllers[index]!.signal
    const request = {
      teamId: 'fixture', messageId: String(index), sender: 'lead', senderAgentId: 'lead', content: [], signal,
    }
    return dispatchRemote(member, request, {
      maxMessages: 6, maxLinkedResultBytes: 128, operationTimeoutMs: undefined, lifecycle: lifecycle.signal,
      ownRemoteTask: undefined,
      emit(event) { trace.push(event.type) },
    }).then(result => result.text, (error: unknown) => (error as Error).message)
  }))
  await start.promise
  for (const { index, outcome } of steps) {
    if (outcome === 'abort') controllers[index]!.abort(new Error(`abort:${index}`))
  }
  release.resolve()
  const replies = await results
  await member.tail
  return { steps, trace, replies, outcome: member.outcome, error: member.error ?? null }
}
