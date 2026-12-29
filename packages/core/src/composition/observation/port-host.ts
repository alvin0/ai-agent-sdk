import {
  createCoreSpan, snapshotObservationSpan, type CaptureReceipt, type ObservationBoundary,
  type ObservationEvent, type ObservationSpan, type OpenObservationSpanInput,
} from '../../observation/index.ts'
import { sameEnvelope } from '../../observation/envelope-host.ts'
import type { RuntimePlatform } from '../../platform/adapter.ts'
import { timeoutValue } from '../../platform/config.ts'
import { DiagnosticRing, type DiagnosticRingOptions } from '../diagnostics/ring.ts'
import type { RunTerminalRecord } from '../exporter/delivery-types.ts'
import { DeliveryStaging, type StagingFailure } from '../delivery/staging.ts'
import type { RuntimeObservationResource } from '../delivery/resource.ts'
import { DeliveryQueueScheduler, type QueueFlushReport } from '../queue/scheduler.ts'
import { DeliveryQueueStore } from '../queue/store.ts'
import type { QueueAdmission } from '../queue/types.ts'
import { CLOSED_RUNTIME_LOGGER, createCorrelatedRuntimeLogger, createRuntimeLogger,
  type RuntimeLoggerContext } from '../logging/logger.ts'
import type { CorrelationContext } from '../../observation/context.ts'
import { eventHasIntegrationEvidence } from '../logging/integration.ts'
import { LOG_LEVEL_RANK } from '../logging/config.ts'
import type { LogLevel, SdkLogger } from '../../logging/types.ts'
import type { ContentRedactor, ObservationProcessor } from '../../observation/telemetry-types.ts'
import { sanitizeForDelivery, sanitizeObservationEvent } from '../../observation/privacy.ts'
import { RUNTIME_OBSERVATION_DEFAULTS } from './config.ts'
import type { RuntimeObservationHealthSnapshot } from './health.ts'
import { saturatingCounterAdd } from '../common/counter.ts'

import type {
  RuntimeDiagnosticSnapshot, RuntimeObservationPort, RuntimeObservationPortOptions, TerminalCheckpointResult,
} from './port.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import { inactiveObservationPorts } from '../../internal/rust-host/inactive-observation.ts'
import { bindLocalDiagnostics, connectLocalQueue } from '../../internal/rust-host/local-observation.ts'
import { captured, checkpoints } from './checkpoint-host.ts'

type Init = ConstructorParameters<typeof RuntimeObservationPort>

export function bindObservationPort(owner: RuntimeObservationPort, ...args: Init) {
  const state = new ObservationDriver(owner, args)
  const methods = {
    openSpan: state.openSpan, capture: state.capture, checkpoint: state.checkpoint,
    admitTerminal: state.admitTerminal, checkpointTerminal: state.checkpointTerminal,
    flush: state.flush, flushUntil: state.flushUntil, diagnostics: state.diagnostics, health: state.health,
    logger: state.logger, correlatedLogger: state.correlatedLogger,
    integrationEvidenceSnapshot: state.integrationEvidenceSnapshot,
    stagingFailureSnapshot: state.stagingFailureSnapshot,
    observationDeadline: state.observationDeadline, stopAdmission: state.stopAdmission, seal: state.seal,
  }
  for (const [key, method] of Object.entries(methods)) {
    Object.defineProperty(owner, key, { value: method.bind(state), configurable: true, writable: true })
  }
  state.connect()
}

class ObservationDriver {
  private readonly checkpointDriver: ReturnType<typeof checkpoints>
  private readonly retain: boolean
  private readonly store: DeliveryQueueStore
  private readonly scheduler: DeliveryQueueScheduler
  private readonly diagnosticsRing: DiagnosticRing
  private readonly flushTimeoutMs: number
  private readonly stagingFailures: StagingFailure[] = []
  private stagingFailureCount = 0
  private readonly integrationEvidence = { accepted: 0, filtered: 0, dropped: 0, rejected: 0 }
  private readonly minimumLogLevel: LogLevel
  private readonly processors: readonly ObservationProcessor[]
  private readonly redactors: readonly ContentRedactor[]
  private readonly includeErrorStacks: boolean
  private readonly spanBackend: ((input: OpenObservationSpanInput) => ObservationSpan) | undefined
  private readonly shutdownTimeoutMs: number
  private processorFailures = 0
  private readonly platform: RuntimePlatform
  private admissionClosed = false
  private sealed = false

  private readonly resource: RuntimeObservationResource

  private readonly owner: RuntimeObservationPort

  constructor(owner: RuntimeObservationPort, [resource, registrations, runtime, options = {}]: Init) {
    this.owner = owner
    this.resource = resource
    this.platform = runtime.platform
    const resources = runtime.resources
    const mode = options.mode ?? 'operational'
    Object.assign(owner, { resource, mode })
    const rows = registrations.map(row => [row.requirement, row.boundary])
    const requiredBoundary = compositionPolicy<ObservationBoundary>('observationMode', { mode, registrations: rows })
    Object.assign(owner, { requiredBoundary })
    this.flushTimeoutMs = timeoutValue(options.flushTimeoutMs ?? RUNTIME_OBSERVATION_DEFAULTS.flushTimeoutMs)
    this.minimumLogLevel = options.minimumLogLevel ?? 'info'
    if (!(this.minimumLogLevel in LOG_LEVEL_RANK)) throw new TypeError('Invalid minimum log level')
    this.processors = frozenCopy(options.processors)
    this.redactors = frozenCopy(options.redactors)
    this.includeErrorStacks = options.includeErrorStacks ?? false
    this.spanBackend = options.openSpan
    this.shutdownTimeoutMs = timeoutValue(
      options.shutdownTimeoutMs ?? RUNTIME_OBSERVATION_DEFAULTS.shutdownTimeoutMs,
    )
    const staging = new DeliveryStaging(registrations, failure => {
      this.stagingFailureCount = saturatingCounterAdd(this.stagingFailureCount, 1)
      if (this.stagingFailures.length === RUNTIME_OBSERVATION_DEFAULTS.stagingFailures) {
        this.stagingFailures.splice(0, 1)
      }
      this.stagingFailures.push(failure)
    })
    this.retain = registrations.length > 0
    this.store = new DeliveryQueueStore(resource, staging, options, {
      onEvict: entry => {
        if (entry.kind === 'event'
          && eventHasIntegrationEvidence(entry.item as ObservationEvent)) this.integration('dropped')
      },
      retain: this.retain,
    })
    this.scheduler = new DeliveryQueueScheduler(this.store, resource, registrations,
      { resources, drainTimeoutMs: this.flushTimeoutMs })
    const diagnostics = diagnosticOptions(options)
    const hooks = Reflect.get(staging, 'hooks') as { invoke?: unknown }[]
    const direct = this.local(hooks)
    const local = direct ? bindLocalDiagnostics(owner, this.store, resource, diagnostics) : undefined
    this.diagnosticsRing = local ?? new DiagnosticRing(diagnostics)
    this.checkpointDriver = checkpoints({
      scheduler: this.scheduler, deadline: () => this.deadline(), isSealed: () => this.sealed,
    })
  }

  private local(hooks: { invoke?: unknown }[]) {
    return this.direct() && !hooks.some(hook => hook.invoke !== undefined)
  }

  private direct() { return this.processors.length === 0 && this.redactors.length === 0 }

  connect() {
    connectLocalQueue(this.owner, this.scheduler, this.store, (row, signal) => {
      const input = row
      return this.checkpointDriver.event(input, () => this.owner.mode, () => input.admission, signal)
    })
    if (!this.retain && this.spanBackend === undefined && this.direct()) inactiveObservationPorts.add(this.owner)
  }

  openSpan(input: OpenObservationSpanInput): ObservationSpan {
    if (this.spanBackend === undefined) return createCoreSpan(input)
    try {
      const span = snapshotObservationSpan(this.spanBackend.call(this.owner, input))
      if (span !== undefined && span.correlation.runId === input.runId) return span
    } catch { /* Contained as observation health below. */ }
    this.processorFailures = saturatingCounterAdd(this.processorFailures, 1)
    return createCoreSpan(input)
  }

  capture(event: ObservationEvent): CaptureReceipt {
    const admission = this.admitEvent(event)
    this.scheduler.requestDrain()
    return captured(event.eventId, admission)
  }

  checkpoint(event: ObservationEvent, signal?: AbortSignal): Promise<CaptureReceipt> {
    return this.checkpointDriver.event(event, () => this.owner.mode, () => this.admitEvent(event), signal)
  }

  admitTerminal(record: RunTerminalRecord): QueueAdmission { return this.store.admitRunRecord(record) }

  checkpointTerminal(record: RunTerminalRecord, signal?: AbortSignal): Promise<TerminalCheckpointResult> {
    return this.checkpointDriver.terminal(record, () => this.owner.mode, () => this.owner.admitTerminal(record), signal)
  }

  flush(signal?: AbortSignal): Promise<QueueFlushReport> {
    return this.scheduler.flush(this.deadline(), signal)
  }

  /** Runtime close supplies one shared absolute deadline. */
  flushUntil(deadlineAt: number): Promise<QueueFlushReport> {
    return this.scheduler.flush(deadlineAt)
  }

  diagnostics(): RuntimeDiagnosticSnapshot {
    return Object.freeze({ resource: this.resource, ...this.diagnosticsRing.snapshot(),
      observationHealth: this.owner.health() })
  }

  health(): RuntimeObservationHealthSnapshot {
    const queue = this.store.stats(), delivery = this.scheduler.health()
    const snapshot = compositionPolicy<Omit<RuntimeObservationHealthSnapshot, 'integrationEvidence'>>(
      'observationSnapshot', { queue, delivery, processorFailures: this.processorFailures,
        stagingFailures: this.stagingFailureCount, sealed: this.sealed })
    if (snapshot.lastFailure) Object.freeze(snapshot.lastFailure)
    return Object.freeze({ ...snapshot, integrationEvidence: this.integrationEvidenceSnapshot() })
  }

  logger(context?: RuntimeLoggerContext): SdkLogger {
    if (this.admissionClosed) return CLOSED_RUNTIME_LOGGER
    return createRuntimeLogger({ resource: this.resource, platform: this.platform, content: this.store.content,
      redactors: this.redactors, includeErrorStacks: this.includeErrorStacks,
      minimumLevel: this.minimumLogLevel, isClosed: () => this.admissionClosed,
      capture: event => this.owner.capture(event), integration: outcome => this.integration(outcome) }, context)
  }

  /** Only the active run supplies correlation IDs. */
  correlatedLogger(correlation: CorrelationContext, context?: RuntimeLoggerContext): SdkLogger {
    if (this.admissionClosed) return CLOSED_RUNTIME_LOGGER
    return createCorrelatedRuntimeLogger({ resource: this.resource, platform: this.platform,
      content: this.store.content,
      redactors: this.redactors, includeErrorStacks: this.includeErrorStacks,
      minimumLevel: this.minimumLogLevel, isClosed: () => this.admissionClosed,
      capture: event => this.owner.capture(event), integration: outcome => this.integration(outcome) },
    correlation, context)
  }

  integrationEvidenceSnapshot(): Readonly<typeof this.integrationEvidence> {
    return Object.freeze({ ...this.integrationEvidence })
  }

  stagingFailureSnapshot(): readonly StagingFailure[] { return Object.freeze([...this.stagingFailures]) }

  observationDeadline(sharedDeadlineAt: number): number {
    return Math.min(sharedDeadlineAt, this.platform.monotonicNow() + this.shutdownTimeoutMs)
  }

  /** Reject capture and make every retained bound logger a no-op before the final drain. */
  stopAdmission(): void {
    if (this.admissionClosed) return
    this.admissionClosed = true
    this.scheduler.stopAdmission()
  }

  /** Final terminal transition after the close drain has settled or reached its deadline. */
  seal(): void {
    if (this.sealed) return
    this.owner.stopAdmission()
    this.sealed = true
    this.scheduler.seal()
    this.diagnosticsRing.seal()
  }

  private transform(event: ObservationEvent): ObservationEvent {
    const privacy = { content: this.store.content, redactors: this.redactors,
      includeErrorStacks: this.includeErrorStacks }
    if (this.processors.length === 0) return sanitizeForDelivery(event, privacy)
    let current = sanitizeObservationEvent(event, privacy)
    const ok = compositionPolicy<boolean>('observationProcess', this.processors.length, (_, index) => {
      const next = this.processors[index as number]!.transform(current)
      if (next === undefined) return false
      const previous = current
      current = sanitizeObservationEvent(next, privacy)
      return sameEnvelope(previous, current)
    })
    if (!ok) throw new TypeError('Observation processing failed')
    return current
  }

  private admitEvent(event: ObservationEvent): QueueAdmission {
    let current: ObservationEvent
    try {
      current = this.transform(event)
    } catch {
      this.processorFailures = saturatingCounterAdd(this.processorFailures, 1)
      return Object.freeze({ status: 'rejected', reason: 'processor-failed' })
    }
    const admission = this.store.admitEvent(current)
    if (admission.status === 'accepted' && admission.entry?.kind === 'event') {
      this.diagnosticsRing.record(admission.entry.item as ObservationEvent)
    }
    return admission
  }

  private deadline(): number { return this.platform.monotonicNow() + this.flushTimeoutMs }

  private integration(outcome: keyof typeof this.integrationEvidence): void {
    this.integrationEvidence[outcome] = saturatingCounterAdd(this.integrationEvidence[outcome], 1)
  }
}

function frozenCopy<Value>(input: readonly Value[] | undefined): readonly Value[] {
  return Object.freeze([...(input ?? [])])
}

function diagnosticOptions(options: RuntimeObservationPortOptions): DiagnosticRingOptions {
  return {
    ...(options.diagnosticMaxEvents === undefined ? {} : { maxEvents: options.diagnosticMaxEvents }),
    ...(options.diagnosticMaxBytes === undefined ? {} : { maxBytes: options.diagnosticMaxBytes }),
  }
}
