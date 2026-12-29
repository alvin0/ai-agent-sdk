import { compositionTask } from '../../internal/rust-host/composition.ts'
import type { RuntimeResources } from '../../platform/resources.ts'
import {
  AgentRuntimeConstructionError, type ConstructionFailure, type RuntimeComponentCloseReport,
} from '../common/errors.ts'
import { atDeadline, BoundaryFailure } from '../lifecycle/bounded.ts'
import type { RuntimeObservationExporterRegistration } from './types.ts'

type Rows = readonly RuntimeComponentCloseReport[]

/** Hold exporter identities, promises and signals for the core's ordered lifecycle. */
export class RuntimeExporters {
  readonly #resources: RuntimeResources
  readonly #abort: AbortController
  #readiness?: Promise<void>
  #closing?: Promise<Rows>

  readonly registrations: readonly RuntimeObservationExporterRegistration[]

  constructor(registrations: readonly RuntimeObservationExporterRegistration[], resources: RuntimeResources) {
    this.registrations = registrations
    this.#resources = resources
    this.#abort = resources.platform.controller()
  }

  ready(deadlineAt: number, caller?: AbortSignal): Promise<void> {
    if (this.#readiness) return this.#readiness
    this.#readiness = this.#start(deadlineAt, caller)
    void this.#readiness.catch(() => undefined)
    return this.#readiness
  }

  async #start(deadlineAt: number, caller?: AbortSignal) {
    const signals = caller === undefined ? [this.#abort.signal] : [this.#abort.signal, caller]
    const scope = this.#resources.cancellation(signals)
    try {
      await compositionTask('exporterReady', this.registrations.length, 'ready',
        index => this.#perform(Number(index), deadlineAt, scope.signal))
    } catch (error) {
      if (error && typeof error === 'object' && 'failureCode' in error) {
        throw new AgentRuntimeConstructionError(error as ConstructionFailure)
      }
      throw error
    } finally { scope.dispose() }
  }

  close(deadlineAt: number): Promise<Rows> {
    if (this.#closing) return this.#closing
    let resolve!: (value: Rows) => void
    let reject!: (error: unknown) => void
    this.#closing = new Promise<Rows>((done, fail) => { resolve = done; reject = fail })
    this.#abort.abort(new Error('Runtime exporters are closing'))
    void this.#shutdown(deadlineAt).then(resolve, reject)
    return this.#closing
  }

  async #shutdown(deadlineAt: number) {
    const owned = this.registrations.map(row => row.ownership === 'owned')
    const rows = await compositionTask<Rows>('exporterClose', owned, 'shutdown',
      index => this.#perform(Number(index), deadlineAt))
    for (const row of rows) {
      if (row.error !== undefined) Object.freeze(row.error)
      Object.freeze(row)
    }
    return Object.freeze(rows)
  }

  async #perform(index: number, deadlineAt: number, caller?: AbortSignal) {
    try {
      const { exporter } = this.registrations[index]!
      if (caller !== undefined) {
        await atDeadline(this.#resources, deadlineAt, signal => exporter.ready?.(signal), { caller })
      } else if (exporter.shutdown !== undefined) {
        await atDeadline(this.#resources, deadlineAt, exporter.shutdown)
      }
      return null
    } catch (error) {
      return error instanceof BoundaryFailure ? error.reason : 'failed'
    }
  }
}
