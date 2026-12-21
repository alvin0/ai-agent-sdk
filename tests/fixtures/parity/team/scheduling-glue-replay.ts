import { ManagedWorkerScheduling } from '../../../../packages/core/src/agent/team/managed-scheduling.ts'
import type { WorkerRuntime } from '../../../../packages/core/src/agent/team/managed-types.ts'

export async function replayTeamScheduling() {
  const worker = (name: string, writes: string[], status: WorkerRuntime['status'], dependencies: WorkerRuntime[] = []) =>
    ({ status, dependencies, closing: false, request: { name, writes }, session: { isRunning: false } }) as unknown as WorkerRuntime
  const producer = worker('producer', ['src'], 'running')
  const first = worker('first', ['other'], 'pending', [producer])
  const second = worker('second', ['elsewhere'], 'pending', [producer])
  const workers = new Map([producer, first, second].map(item => [item.request.name, item]))
  const starts: string[] = []
  const host = {
    options: { writeScopePolicy: 'warn' },
    signal: new AbortController().signal,
    workers,
    team: { members: () => [] },
    preparing: () => [],
    async startWorker(item: WorkerRuntime) {
      starts.push(item.request.name)
      await Promise.resolve()
      starts.push(item.request.name + ':started')
    },
  } as unknown as ConstructorParameters<typeof ManagedWorkerScheduling>[0]
  const scheduling = new ManagedWorkerScheduling(host)
  const names = scheduling.resolveDependencies(['producer', 'producer', 'first'])
  const overlaps = scheduling.checkWriteScopes({ ...second.request, writes: ['src/file'] }, [])
  const afterDependency = scheduling.checkWriteScopes({ ...second.request, writes: ['src/file'] }, [producer])
  scheduling.retainWrites(producer)
  producer.status = 'completed'
  const draining = scheduling.workerHasWork(producer)
  await scheduling.releaseDependents(producer)
  scheduling.releaseWrites(producer)
  const released = scheduling.workerHasWork(producer)
  return { names, overlaps, afterDependency, draining, starts, released }
}
