import { plannedOrder, registrationPlan } from '../../runtime/registry-plan.ts'
import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import type { AdapterRegistrationHandle } from '../../plugin/provider-plugin.ts'
import { compositionPolicy, requireCompositionRuntime, scalar } from '../../internal/rust-host/composition.ts'
import type { EmbeddingActivation } from '../../internal/rust-runtime/index.ts'
import { arrayData } from '../common/data.ts'
import { COMPOSITION_LIMITS } from '../common/config.ts'
import { AgentRuntimeConstructionError, checkPreflightAbort, type ConstructionFailure,
  type RuntimeComponentCloseReport } from '../common/errors.ts'
import { beginCoreCapabilityOperation } from '../logging/capability.ts'
import type { ProviderCleanupDeadline, ProviderRegistration } from './activation.ts'
import type { ProviderActivationHost, ProviderActivationOptions, CleanupCode } from './activation-host.ts'

type Registration = { active: boolean; handle: AdapterRegistrationHandle; routes: readonly string[] }
type Input = ConstructorParameters<typeof ProviderActivationHost>[0]

export const providerLifecycleError = () => new AgentSdkError('Provider registration is outside setup or cleanup',
  'PROVIDER_REGISTRAR_SEALED')
export const providerClaimError = () => new AgentSdkError(
  'Provider registration must cover its declared routes exactly once', 'PROVIDER_CLAIMS_INVALID',
)
/** Reject and observe asynchronous returns without reading a then property a second time. */
export function asynchronous(value: unknown): boolean {
  if ((typeof value !== 'object' || value === null) && typeof value !== 'function') return false
  let then: unknown
  try { then = Reflect.get(value, 'then') } catch { return true }
  if (typeof then !== 'function') return false
  void new Promise((resolve, reject) => { Reflect.apply(then, value, [resolve, reject]) }).catch(() => undefined)
  return true
}

export function closeRow(id: string, code?: CleanupCode): RuntimeComponentCloseReport {
  const row = compositionPolicy<RuntimeComponentCloseReport>('providerActivation',
    { action: 'closeRow', input: { id, code } })
  if (row.error) Object.freeze(row.error)
  return Object.freeze(row)
}

export function installProviders<T extends Input['provider']>(providers: readonly T[],
  options: ProviderActivationOptions, start: (provider: T, installed: ProviderRegistration[],
    index: number) => void): readonly ProviderRegistration[] {
  checkPreflightAbort(options.signal)
  const installed = options.shared?.installed ?? []
  const offset = installed.length
  const order = plannedOrder(providers)
    ?? compositionPolicy<number[]>('providerActivation', { action: 'install', input: providers.length })
  for (const index of order) start(providers[index]!, installed, offset + index)
  return Object.freeze([...installed])
}

function decision<T>(action: string, input: unknown) {
  return compositionPolicy<T>('providerActivation', { action, input })
}

export function bindActivation(owner: ProviderActivationHost, input: Input) {
  const driver = new Activation(owner, input)
  const { install, setup, closeGeneration, registerRoutes, use } = driver
  for (const [key, method] of Object.entries({ install, setup, closeGeneration, registerRoutes, use })) {
    Object.defineProperty(owner, key, { value: method.bind(driver), configurable: true, writable: true })
  }
}

class Activation {
  readonly owner: ProviderActivationHost
  readonly input: Input
  readonly reportId: string
  readonly setupOperation: ReturnType<typeof beginCoreCapabilityOperation>
  readonly rows: Registration[] = []
  phase: EmbeddingActivation | undefined
  cleanup: (() => unknown) | undefined
  deadline: ProviderCleanupDeadline | undefined
  report: RuntimeComponentCloseReport | undefined
  aborted: boolean | undefined
  code = 'CAPABILITY_STARTUP_FAILED'

  constructor(owner: ProviderActivationHost, input: Input) {
    this.owner = owner
    this.input = input
    this.phase = new (requireCompositionRuntime().EmbeddingActivation)()
    this.reportId = `provider-${input.index}`
    const child = input.logger.child({ providerIndex: input.index })
    this.setupOperation = beginCoreCapabilityOperation(child, 'core-provider', 'setup')
  }

  install(register: () => (() => void) | undefined) {
    const { installed, provider, options: { signal, deadlines } } = this.input
    try {
      checkPreflightAbort(signal)
      if (expired(deadlines?.startup)) {
        this.code = 'CAPABILITY_STARTUP_TIMEOUT'
        throw new Error('Provider startup deadline exhausted')
      }
      const dispose = register()
      this.phase!.commit()
      installed.push(Object.freeze({ id: provider.id, close: this.closer(dispose) }))
      checkPreflightAbort(signal)
    } catch (error) {
      this.rollback(error)
    }
  }

  private closer(dispose: (() => void) | undefined) {
    let report: RuntimeComponentCloseReport | undefined
    return (deadline?: ProviderCleanupDeadline) => {
      if (report) return report
      this.deadline = deadline
      if (this.input.embedding) report = this.finish()
      else {
        report = closeRow(this.reportId)
        try { dispose?.() } catch {
          report = this.report ?? closeRow(this.reportId, 'CAPABILITY_CLEANUP_FAILED')
        }
      }
      return report
    }
  }

  private release() {
    this.phase?.free?.()
    this.phase = undefined
  }

  private rollback(error: unknown): never {
    const { options, installed } = this.input
    const aborted = this.aborted ?? options.signal?.aborted === true
    if (aborted) this.setupOperation.abort()
    else this.setupOperation.fail(error)
    const deadline = options.deadlines?.rollback()
    const facts = { id: this.reportId, code: this.code, aborted, count: installed.length }
    const { order, failure } = decision<{ order: number[]; failure: ConstructionFailure }>('activationFailure', facts)
    const cleanup = this.report ? [this.report] : []
    for (const index of order) cleanup.push(installed[index]!.close(deadline))
    this.release()
    throw new AgentRuntimeConstructionError({ ...failure, cleanup })
  }

  setup(invoke: () => unknown) {
    const { options, embedding } = this.input
    try {
      const result = invoke()
      this.phase!.seal()
      if (typeof result === 'function') this.cleanup = result as () => unknown
      const status = setupResult(result)
      const verdict = this.verdict(status)
      if (verdict === 'async') {
        this.code = 'PROVIDER_SETUP_ASYNC_UNSUPPORTED'
        throw new Error('Asynchronous provider setup is unsupported')
      }
      checkPreflightAbort(options.signal)
      if (verdict === 'claims') throw providerClaimError()
      this.setupOperation.success()
    } catch (error) {
      this.setupFailure(error, embedding)
      throw error
    }
  }

  private verdict(status: string) {
    const { provider, embedding } = this.input
    const plan = registrationPlan(provider)
    const [first] = this.rows
    if (plan && status === 'ready' && this.rows.length === 1 && first?.active && first.routes === plan.routes) {
      return plan.ready
    }
    return decision<string>('setup', { routes: provider.routes, active: this.active(), embedding, status })
  }

  private setupFailure(error: unknown, embedding: boolean) {
    const { options } = this.input
    if (options.signal?.aborted === true) this.setupOperation.abort()
    else this.setupOperation.fail(error)
    this.aborted = options.signal?.aborted === true
    this.phase?.seal()
    const facts = { embedding, cleanup: this.cleanup !== undefined, active: this.rows.some(row => row.active) }
    if (decision<boolean>('setupFailure', facts)) this.finish()
  }

  closeGeneration() {
    if (this.finish().status !== 'closed') throw new Error('Provider cleanup did not complete')
  }

  private rollbackDeadline() {
    const { options } = this.input
    this.aborted ??= options.signal?.aborted === true
    this.deadline ??= options.deadlines?.rollback()
  }

  private finish(): RuntimeComponentCloseReport {
    const admission = this.phase?.beginCleanup() ?? 0
    if (admission === 0) return this.report ?? closeRow(this.reportId)
    let result: RuntimeComponentCloseReport
    try {
      if (admission === 1) this.rollbackDeadline()
      result = this.cleanupRows()
    } catch {
      result = closeRow(this.reportId, 'CAPABILITY_CLEANUP_FAILED')
    } finally { this.release() }
    this.report = result
    return result
  }

  private cleanupRows() {
    const { embedding } = this.input
    const facts = { embedding, count: this.rows.length, callback: this.cleanup !== undefined,
      expired: (embedding || !!this.cleanup) && expired(this.deadline) }
    const plan = decision<{ release: number[]; invoke: boolean; timeout: boolean }>('cleanup', facts)
    for (const index of plan.release) releaseRoute(this.rows[index]!)
    const pending = plan.invoke && asynchronous(this.cleanup!.call(this.owner))
    if (plan.timeout) return closeRow(this.reportId, 'CAPABILITY_CLEANUP_TIMEOUT')
    return closeRow(this.reportId, pending ? 'PROVIDER_CLEANUP_ASYNC_UNSUPPORTED' : undefined)
  }

  private checkSetup() {
    if (!this.phase?.canSetup()) throw providerLifecycleError()
    checkPreflightAbort(this.input.options.signal)
  }

  private active(except?: Registration) {
    return this.rows.filter(row => row.active && row !== except).flatMap(row => row.routes)
  }

  private routes(input: readonly string[], except?: Registration) {
    this.checkSetup()
    const { provider } = this.input
    const plan = registrationPlan(provider)
    if (plan && input === provider.routes && !this.rows.length) return plan.routes
    const occupied = this.input.embedding ? [] : this.active(except)
    const routes = arrayData(input, COMPOSITION_LIMITS.routesPerProvider).map(scalar)
    const facts = { routes, occupied, allowed: this.input.provider.routes, replacing: except !== undefined }
    if (!decision<boolean>('claims', facts)) throw providerClaimError()
    return Object.freeze(routes as string[])
  }

  registerRoutes(input: readonly string[], register: (routes: readonly string[]) => AdapterRegistrationHandle) {
    const routes = this.routes(input)
    const row: Registration = { active: true, routes, handle: register(routes) }
    this.rows.push(row)
    const release = (() => {
      if (this.phase?.canDispose() === false) throw providerLifecycleError()
      if (!row.active) return
      row.handle()
      row.active = false
    }) as AdapterRegistrationHandle
    release.replace = next => {
      if (!row.active) throw providerLifecycleError()
      const routes = this.routes(next, row)
      row.handle.replace(routes)
      row.routes = routes
    }
    return Object.freeze(release)
  }

  use(register: () => () => void) {
    this.checkSetup()
    const release = register()
    let released = false
    return () => {
      if (this.phase?.canDispose() === false) throw providerLifecycleError()
      if (released) return
      released = true
      release()
    }
  }
}

function setupResult(result: unknown) {
  if (asynchronous(result)) return 'async'
  return result === undefined || typeof result === 'function' ? 'ready' : 'invalid'
}

function releaseRoute(row: Registration) {
  if (!row.active) return
  row.active = false
  try { row.handle() } catch { /* Best effort during rollback. */ }
}

function expired(deadline?: ProviderCleanupDeadline) {
  return deadline !== undefined && deadline.now() >= deadline.at
}
