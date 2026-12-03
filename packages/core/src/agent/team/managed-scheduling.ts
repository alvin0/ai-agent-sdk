/** Schedules dependencies while retaining write claims for unfinished follow-ups. */
import type { AgentTeam } from './team.ts'
import type { ManagedAgentTeamOptions, ResolvedManagedAgentSpawnRequest, WorkerRuntime } from './managed-types.ts'
import {
  memberName,
} from './managed-validation.ts'
import { prepareScopeConflicts } from './managed-write-scopes.ts'
import { managedWorkerState, managedWorkerStatusCode, workerIsSettled, WORKER_STATE } from './managed-outcomes.ts'
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'

interface ManagedSchedulingHost {
  readonly options: ManagedAgentTeamOptions
  readonly team: AgentTeam
  readonly signal: AbortSignal
  readonly workers: ReadonlyMap<string, WorkerRuntime>
  preparing(): Iterable<{ readonly request: ResolvedManagedAgentSpawnRequest }>
  hasInputs?(runtime: WorkerRuntime): boolean
  startWorker(runtime: WorkerRuntime): Promise<void>
}

export class ManagedWorkerScheduling {
  /** Closed roster entries may still own an in-flight follow-up after a bounded close. */
  private readonly drainingWrites = new Set<WorkerRuntime>()

  constructor(private readonly host: ManagedSchedulingHost) {}

  retainWrites(runtime: WorkerRuntime): void { this.drainingWrites.add(runtime) }

  releaseWrites(runtime: WorkerRuntime): void { this.drainingWrites.delete(runtime) }

  /**
   * Check the named dependencies and return them deduplicated.
   *
   * A dependency can only name a worker that already exists, and a new worker
   * is not yet nameable by anything, so the graph cannot contain a cycle by
   * construction — no cycle check is needed here, and a `dependsOn` that could
   * name a future worker would need one.
   */
  resolveDependencies(names: readonly string[]): readonly string[] {
    return [...new Set(names.map((name) => {
      const address = memberName(name)
      if (!this.host.workers.has(address)) {
        throw new Error(
          `unknown dependency '${address}'; a worker can only depend on one that already exists`,
        )
      }
      return address
    }))]
  }

  /**
   * Judge a new worker's write scopes against the ones already in flight.
   *
   * Only workers that could run AT THE SAME TIME conflict. One that this
   * worker depends on, directly or through others, writes its files before
   * this one begins, so sharing a scope with it is ordinary sequential work —
   * and is in fact the fix the refusal points at.
   * @param request - The resolved spawn request.
   * @returns Warnings to record; throws instead under the `reject` policy.
   */
  checkWriteScopes(request: ResolvedManagedAgentSpawnRequest,
    dependencies: readonly WorkerRuntime[]): readonly string[] {
    const policy = this.host.options.writeScopePolicy ?? 'reject'
    if (policy === 'off' || request.writes.length === 0) return []
    const ancestors = this.ancestorsOf(dependencies)
    const found: string[] = []
    const runningRoster = new Set(this.host.team.members().filter(member => member.status === 'running')
      .map(member => member.conversationId))
    const others = [
      ...[...this.host.workers.values()].filter(other => (managedWorkerState(other.status) & WORKER_STATE.active) !== 0
        || this.workerHasWork(other, runningRoster))
        .filter(other => !ancestors.has(other)),
      ...this.drainingWrites,
      ...[...this.host.preparing()].filter(other => other.request.name !== request.name),
    ]
    const conflicts = prepareScopeConflicts(request.writes)
    for (const other of others) {
      const clash = conflicts.all(other.request.writes)
      if (clash.length === 0) continue
      const detail = `'${other.request.name}' also writes ${clash.join(', ')}`
      if (policy === 'reject') {
        throw new Error(
          `worker '${request.name}' would write files another running worker writes: ${detail}.`
          + ` Add '${other.request.name}' to dependsOn so it runs after, or narrow the scopes`
          // Observed in a real run: four read-only researchers each declared the
          // same placeholder scope and collided over a file none of them would
          // ever write. The refusal used to offer only dependsOn and narrowing,
          // which sends a worker that writes nothing looking for a better fake
          // path instead of dropping the field.
          + ' — or omit writes entirely if this worker only reads.',
        )
      }
      found.push(detail)
    }
    return found
  }

  /** Every worker reachable through `dependsOn`, transitively. */
  private ancestorsOf(workers: readonly WorkerRuntime[], seen = new Set<WorkerRuntime>()): Set<WorkerRuntime> {
    for (const runtime of workers) {
      if (seen.has(runtime)) continue
      seen.add(runtime)
      this.ancestorsOf(runtime.dependencies, seen)
    }
    return seen
  }

  /** Includes team-owned follow-ups queued between session runs. */
  workerHasWork(runtime: WorkerRuntime, runningRoster?: ReadonlySet<string | undefined>): boolean {
    return runtime.session.isRunning || this.drainingWrites.has(runtime) || this.host.hasInputs?.(runtime) === true
      || (runningRoster === undefined
        ? this.host.team.members().some(member => member.name === runtime.request.name
          && member.conversationId === runtime.session.conversationId && member.status === 'running')
        : runningRoster.has(runtime.session.conversationId))
  }

  /** Whether every named worker has reached a final state without conflicting active writes. */
  dependenciesSettled(workers: readonly WorkerRuntime[], writes: readonly string[] = []): boolean {
    if (workers.length === 0) return true
    let conflicts: ReturnType<typeof prepareScopeConflicts> | undefined
    const checkWrites = () => (this.host.options.writeScopePolicy ?? 'reject') === 'reject' && writes.length > 0
    const hasConflict = (runtime: WorkerRuntime) => {
      conflicts ??= prepareScopeConflicts(writes)
      return conflicts.any(runtime.request.writes)
    }
    const plan = getRustRuntime()?.managedDependenciesReady
    if (plan === undefined) return workers.every(runtime => workerIsSettled(runtime.status)
      && (!checkWrites() || !hasConflict(runtime) || !this.workerHasWork(runtime)))
    return plan(workers.length, (index, fact) => {
      const runtime = workers[index]!
      switch (fact) {
        case 0: return managedWorkerStatusCode(runtime.status)
        case 1: return Number(checkWrites())
        case 2: return Number(hasConflict(runtime))
        default: return Number(this.workerHasWork(runtime))
      }
    })
  }

  /**
   * Start whatever was waiting on the worker that just settled.
   *
   * Dependents are released when their dependencies SETTLE, not when they
   * succeed. Requiring success would let one failed worker strand every step
   * planned after it, and a plan that stalls silently is worse than one whose
   * later stages are told the earlier ones broke — which is exactly what they
   * are told: each dependent starts with what its dependencies produced.
   */
  async releaseDependents(finished: WorkerRuntime): Promise<void> {
    if (this.host.signal.aborted) return
    const workers = [...this.host.workers.values()]
    const plan = getRustRuntime()?.managedDependentReleasePlan
    const ready = plan === undefined
      ? workers.filter(runtime => (managedWorkerState(runtime.status) & WORKER_STATE.pending) !== 0
        && !runtime.closing
        && runtime.dependencies.includes(finished)
        && this.dependenciesSettled(runtime.dependencies, runtime.request.writes))
      : Array.from(plan(workers.length, (index, fact) => this.readDependent(workers[index]!, finished, fact)),
        index => workers[index]!)
    for (const runtime of ready) {
      await this.host.startWorker(runtime)
    }
  }

  private readDependent(runtime: WorkerRuntime, finished: WorkerRuntime, fact: number): number {
    switch (fact) {
      case 0: return managedWorkerStatusCode(runtime.status)
      case 1: return Number(runtime.closing)
      case 2: return Number(runtime.dependencies.includes(finished))
      default: return Number(this.dependenciesSettled(runtime.dependencies, runtime.request.writes))
    }
  }

}
