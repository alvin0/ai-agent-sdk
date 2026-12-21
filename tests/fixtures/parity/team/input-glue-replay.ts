import { connectInput, type InputHost } from '../../../../packages/core/src/agent/team/rust-input-host.ts'
import type { WorkerRuntime } from '../../../../packages/core/src/agent/team/managed-types.ts'

interface InputRecording {
  trace: unknown[]
  admitted: string[]
  outstanding: readonly unknown[]
  status: WorkerRuntime['status']
  result: WorkerRuntime['result']
}

export async function replayTeamInput(): Promise<InputRecording> {
  const trace: unknown[] = []
  const runtime = {
    status: 'completed', settledComplete: true, settled: Promise.resolve(),
    session: { definition: { id: 'agent' }, conversationId: 'thread' }, evidence: {},
  } as WorkerRuntime
  const response = {
    text: 'answer', outcome: { reason: { kind: 'stop' }, completed: true, completion: { saved: 1 } },
  }
  const host = {
    signal: new AbortController().signal,
    maxPendingInputs: 2,
    team: {
      messageByteLimit: 1024,
      async whenIdle() { trace.push('idle') },
      async sendMessage({ from, target, message }: Record<string, string>) { trace.push({ from, target, message }) },
      recordOutcome(target: string, outcome: unknown) { trace.push({ target, outcome }) },
    },
    worker: (name: string) => name === 'worker' ? runtime : undefined,
    admit() { trace.push('admit') },
    async run() { trace.push('dispatch'); return response },
    async report(_worker: unknown, summary: string) { trace.push(summary) },
    async releaseDependents() { trace.push('dependents') },
  } as unknown as InputHost
  const input = connectInput(host)
  input.enqueue('lead', 'worker', 'continue', false)
  const outstanding = input.outstanding()
  await outstanding[0]!.settled
  return { trace, admitted: outstanding.map(item => item.name), outstanding: input.outstanding(), status: runtime.status, result: runtime.result }
}
