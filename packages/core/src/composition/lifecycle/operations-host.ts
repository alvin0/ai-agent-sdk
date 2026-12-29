import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { compositionPolicy, requireCompositionRuntime } from '../../internal/rust-host/composition.ts'
import { timeoutValue } from '../../platform/config.ts'
import type { CancellationScope, RuntimeResources } from '../../platform/resources.ts'
import { RUNTIME_OPERATION_KINDS, type OperationLease, type OperationOptions, type QuiescenceReport,
  type RuntimeOperationKind } from './types.ts'

interface Transitions {
  runtimeTransition(snapshot: number, event: number, aborted: boolean, settled: boolean): number
  leaseTransition(snapshot: number, event: number): number
}

interface Entry {
  readonly kind: RuntimeOperationKind
  readonly cancellation: CancellationScope
  readonly seal: () => void
  state: number
}

type CloseOptions = { readonly timeoutMs: number; readonly signal?: AbortSignal }
type End = QuiescenceReport['quiescenceEnd']

const status = 0, startClose = 1, checkDrain = 2, completeDrain = 3, finishClose = 4
const isOpen = 0, isSettled = 1, sealLease = 2, settleLease = 3

function step(entry: Entry, event: number): boolean {
  const binding = requireCompositionRuntime() as ReturnType<typeof requireCompositionRuntime> & Transitions
  const next = binding.leaseTransition(entry.state, event)
  entry.state = next & 255
  return (next >>> 8) !== 0
}

function cancelled(): AgentSdkError {
  return new AgentSdkError('Runtime operation was cancelled', 'RUNTIME_OPERATION_ABORTED')
}

function report(entries: readonly Entry[], reason: End): QuiescenceReport {
  const rows = entries.map(entry => [entry.kind, entry.cancellation.signal.aborted, step(entry, isSettled)])
  const result = compositionPolicy<QuiescenceReport>('runtimeQuiescence', { entries: rows, reason })
  for (const row of result.operations) Object.freeze(row)
  Object.freeze(result.operations)
  return Object.freeze(result)
}

/** The binding retains signals and pending promises. Only scalar core snapshots cross the boundary. */
export class RuntimeOperations {
  private readonly root: AbortController
  private readonly active = new Set<Entry>()
  private state = 0
  private notify: (() => void) | undefined
  private quiescence: Promise<QuiescenceReport> | undefined
  private deadline: number | undefined

  constructor(private readonly resources: RuntimeResources) {
    this.root = resources.platform.controller()
  }

  private transition(event: number, aborted = false, settled = false) {
    const binding = requireCompositionRuntime() as ReturnType<typeof requireCompositionRuntime> & Transitions
    const next = binding.runtimeTransition(this.state, event, aborted, settled)
    this.state = next & 255
    return next >>> 8
  }

  get status(): 'active' | 'closing' | 'closed' {
    switch (this.transition(status)) {
      case 0: return 'active'
      case 1: return 'closing'
      default: return 'closed'
    }
  }

  get activeCount(): number { return this.active.size }

  assertActive(): void {
    const phase = this.status
    if (phase !== 'active') throw new AgentSdkError(
      'Runtime is not accepting operations', phase === 'closed' ? 'RUNTIME_CLOSED' : 'RUNTIME_CLOSING',
    )
  }

  acquire(kind: RuntimeOperationKind, options: OperationOptions = {}): OperationLease {
    this.assertActive()
    if (!RUNTIME_OPERATION_KINDS.includes(kind)) throw new TypeError('Unknown runtime operation kind')
    const signal = options.signal
    const timeoutMs = options.timeoutMs
    if (timeoutMs !== undefined) timeoutValue(timeoutMs)
    if (signal?.aborted) throw cancelled()
    this.assertActive()
    const signals = signal === undefined ? [this.root.signal] : [this.root.signal, signal]
    const cancellation = this.resources.cancellation(signals, timeoutMs)
    let seal!: () => void
    const whenSealed = new Promise<void>(resolve => { seal = resolve })
    const entry: Entry = { kind, cancellation, seal, state: 0 }
    // Capturing a platform controller or registering a listener can reenter close.
    try { this.assertActive() } catch (error) { cancellation.dispose(); throw error }
    this.active.add(entry)
    return Object.freeze({
      signal: cancellation.signal, whenSealed,
      publish: (commit: () => void): boolean => {
        if (!step(entry, isOpen) || this.status === 'closed') return false
        commit()
        return true
      },
      settle: (): void => {
        if (!step(entry, settleLease)) return
        this.active.delete(entry)
        cancellation.dispose()
        this.notify?.()
      },
    })
  }

  execute<T>(kind: RuntimeOperationKind, options: OperationOptions,
    work: (lease: OperationLease) => Promise<T>): Promise<T> {
    const lease = this.acquire(kind, options)
    const task = Promise.resolve().then(() => {
      if (lease.signal.aborted) throw cancelled()
      return work(lease)
    }).then(value => {
      if (lease.signal.aborted) throw cancelled()
      return value
    })
    const sealed = lease.whenSealed.then((): never => { throw cancelled() })
    const result = Promise.race([task, sealed]).finally(() => lease.settle())
    void result.catch(() => undefined)
    return result
  }

  /** Lock synchronously, including against work started by an abort listener. */
  beginClose(options: CloseOptions): Promise<QuiescenceReport> {
    if (this.quiescence !== undefined) return this.quiescence
    const timeoutMs = timeoutValue(options.timeoutMs)
    const caller = options.signal
    this.deadline = this.resources.platform.monotonicNow() + timeoutMs
    let resolve!: (value: QuiescenceReport) => void
    this.quiescence = new Promise(done => { resolve = done })
    this.transition(startClose)
    const entries = [...this.active]
    const releases: (() => void)[] = []
    let ended = false
    const finish = (reason: End) => {
      if (ended) return
      ended = true
      this.notify = undefined
      for (const release of releases.splice(0).reverse()) release()
      for (const entry of entries) {
        if (!step(entry, sealLease)) continue
        entry.cancellation.dispose()
        this.active.delete(entry)
        entry.seal()
      }
      const result = report(entries, reason)
      this.transition(completeDrain)
      resolve(result)
    }
    // A synchronous settlement must not remove a later listener during root dispatch.
    this.root.abort(new Error('Runtime is closing'))
    this.notify = () => {
      const verdict = this.transition(checkDrain, Boolean(caller?.aborted), this.active.size === 0)
      if (verdict === 1) finish('settled')
      if (verdict === 2) finish('caller-abort')
    }
    this.notify()
    if (!ended) this.subscribe(caller, finish, releases)
    return this.quiescence
  }

  private subscribe(caller: AbortSignal | undefined, finish: (reason: End) => void, releases: (() => void)[]) {
    const keep = (release: () => void) => {
      if (this.notify) releases.push(release)
      else release()
    }
    if (caller !== undefined) keep(this.resources.onAbort(caller, () => finish('caller-abort')))
    if (!this.notify) return
    const remaining = this.remainingCloseMs()
    if (remaining === 0) finish('timeout')
    else keep(this.resources.after(Math.ceil(remaining), () => finish('timeout')))
  }

  remainingCloseMs(): number {
    return Math.max(0, this.closeDeadlineAt() - this.resources.platform.monotonicNow())
  }

  closeDeadlineAt(): number {
    if (this.deadline === undefined) throw new Error('Runtime close has not started')
    return this.deadline
  }

  finishClose(): void {
    const verdict = this.transition(finishClose)
    if (verdict === 0) throw new Error('Runtime operations have not quiesced')
    if (verdict === 1) this.resources.close()
  }
}
