import { installedCatalog } from '../model-catalog/installed.ts'
import { compositionPolicy, install } from '../../internal/rust-host/composition.ts'
import { ModelRegistry } from '../../runtime/registry.ts'
import { EmbeddingRegistry } from '../embedding/registry.ts'
import { RuntimeEmbedding } from '../embedding/manager.ts'
import type { EmbeddingModelHandle, EmbeddingModelOptions } from '../../embedding/handle.ts'
import { createRuntimePlatform, type RuntimePlatform } from '../../platform/adapter.ts'
import { RuntimeResources } from '../../platform/resources.ts'
import { createRuntimeResource } from '../delivery/resource.ts'
import { RuntimeObservationPort, type RuntimeDiagnosticSnapshot } from '../observation/port.ts'
import { prepareOwner } from './options-host.ts'
import { providerTopology } from '../provider/model-selection.ts'
import type { ProviderRegistration } from '../provider/activation.ts'
import type { RuntimeProviderInfo } from '../provider/types.ts'
import { activateRuntimeCapabilities } from '../startup.ts'
import { RuntimeOperations } from '../lifecycle/operations.ts'
import { atDeadline } from '../lifecycle/bounded.ts'
import { SessionLifecycleTracker } from '../../agent/hooks/session.ts'
import type { QuiescenceReport } from '../lifecycle/types.ts'
import type { RuntimeComponentCloseReport } from '../common/errors.ts'
import type { SdkLogger } from '../../logging/types.ts'
import type { RuntimeLoggerContext } from '../logging/logger.ts'
import { captureCloseSignal, type CapturedRuntimeOwnerOptions } from './config.ts'
import type { RuntimeCloseReport, RuntimeCompositionView, RuntimeOwnerOptions } from './types.ts'
import { bindRuntimeAgentDefinition } from '../agent/definition.ts'
import { createRuntimeAgent } from '../agent/session.ts'
import type { RuntimeAgent, RuntimeAgentBindingInput } from '../agent/types.ts'
import type { ProviderSelection } from '../provider/types.ts'
import { RuntimeModelCatalog } from '../model-catalog/manager.ts'
import type { ModelCatalogOptions } from '../../contract/model-info.ts'
import type { RuntimeModelCatalogSnapshot } from '../model-catalog/types.ts'
import { createRuntimeAgentTeam } from '../team/runtime.ts'
import type { RuntimeAgentTeam, RuntimeAgentTeamOptions, RuntimeTeamRegistration } from '../team/types.ts'

interface RuntimeCompositionOwnerInput {
  codeMode?: RuntimeOwnerOptions['experimentalCodeMode']
  registry: ModelRegistry
  operations: RuntimeOperations
  platform: RuntimePlatform
  resources: RuntimeResources
  observation: RuntimeObservationPort
  resource: import('../delivery/resource.ts').RuntimeObservationResource
  topology: readonly RuntimeProviderInfo[]
  selection: ProviderSelection
  providersOwned: readonly ProviderRegistration[]
  exporters: Awaited<ReturnType<typeof activateRuntimeCapabilities>>['exporters']
  closeTimeoutMs: number
  embeddingRegistry?: EmbeddingRegistry
}

/** Internal composition owner used to finish lifecycle semantics before the public agent surface is exported. */
export class RuntimeCompositionOwner implements RuntimeCompositionView {
  readonly registry: ModelRegistry
  readonly operations: RuntimeOperations
  readonly sessionLifecycles = new SessionLifecycleTracker()
  #closing: Promise<RuntimeCloseReport> | undefined
  readonly #codeMode: RuntimeOwnerOptions['experimentalCodeMode']
  readonly #catalogs: RuntimeModelCatalog
  readonly #embeddings: RuntimeEmbedding
  private readonly teams: RuntimeTeamRegistration[] = []
  private readonly closedTeams: RuntimeComponentCloseReport[] = []

  readonly #platform: RuntimePlatform
  readonly resources: RuntimeResources
  readonly observation: RuntimeObservationPort
  readonly resource: import('../delivery/resource.ts').RuntimeObservationResource
  readonly #topology: readonly RuntimeProviderInfo[]
  /** Model overrides resolve against this runtime's captured routes. */
  readonly selection: ProviderSelection
  readonly #providersOwned: readonly ProviderRegistration[]
  readonly #exporters: Awaited<ReturnType<typeof activateRuntimeCapabilities>>['exporters']
  readonly #closeTimeoutMs: number
  readonly embeddingRegistry: EmbeddingRegistry

  constructor(input: RuntimeCompositionOwnerInput) {
    const { registry, operations, platform, resources, observation, resource, topology, selection,
      providersOwned, exporters, closeTimeoutMs, embeddingRegistry = new EmbeddingRegistry() } = input
    this.#codeMode = input.codeMode
    this.#platform = platform
    this.resources = resources
    this.observation = observation
    this.resource = resource
    this.#topology = topology
    this.selection = selection
    this.#providersOwned = providersOwned
    this.#exporters = exporters
    this.#closeTimeoutMs = closeTimeoutMs
    this.embeddingRegistry = embeddingRegistry
    this.registry = registry
    this.operations = operations
    this.#catalogs = new RuntimeModelCatalog({ registry, operations, resources }, topology)
    install(this, {
      providers: this.providers.bind(this), modelCatalog: this.modelCatalog.bind(this),
      embeddingModel: this.embeddingModel.bind(this), agent: this.agent.bind(this), team: this.team.bind(this),
      logger: this.logger.bind(this), diagnostics: this.diagnostics.bind(this), close: this.close.bind(this),
    })
    this.#embeddings = new RuntimeEmbedding({
      registry: this.embeddingRegistry, operations, observation, resource,
    })
  }

  providers(): readonly RuntimeProviderInfo[] { return this.#topology }
  modelCatalog(route: string, options?: ModelCatalogOptions): Promise<RuntimeModelCatalogSnapshot> {
    return this.#catalogs.get(route, options)
  }
  embeddingModel(options: EmbeddingModelOptions): EmbeddingModelHandle {
    return this.#embeddings.model(options)
  }
  agent(input: RuntimeAgentBindingInput): RuntimeAgent {
    this.operations.assertActive()
    return createRuntimeAgent(this, bindRuntimeAgentDefinition(input, this.selection, this.#codeMode))
  }
  team(input: RuntimeAgentTeamOptions): RuntimeAgentTeam {
    const registration = createRuntimeAgentTeam(this, input, closed => this.retireTeam(closed))
    this.teams.push(registration)
    return registration.view
  }
  logger(context?: RuntimeLoggerContext): SdkLogger { return this.observation.logger(context) }
  diagnostics(): RuntimeDiagnosticSnapshot { return this.observation.diagnostics() }

  close(input?: { readonly signal?: AbortSignal }): Promise<RuntimeCloseReport> {
    if (this.#closing !== undefined) return this.#closing
    const signal = captureCloseSignal(input)
    let resolve!: (report: RuntimeCloseReport) => void
    let reject!: (error: unknown) => void
    this.#closing = new Promise((done, fail) => { resolve = done; reject = fail })
    const shared = this.#closing
    try {
      const quiescence = this.operations.beginClose({ timeoutMs: this.#closeTimeoutMs,
        ...(signal === undefined ? {} : { signal }) })
      this.observation.stopAdmission()
      void this.finishClose(quiescence).then(resolve, reject)
      return shared
    } catch (error) {
      this.#closing = undefined
      throw error
    }
  }

  private async finishClose(quiescence: Promise<QuiescenceReport>): Promise<RuntimeCloseReport> {
    const { operations, observation, sessionLifecycles, resources } = this
    const now = () => this.#platform.monotonicNow()
    const drained = await quiescence
    this.#embeddings.dispose()
    this.#catalogs.dispose()
    const deadlineAt = operations.closeDeadlineAt()
    const teams = [...this.teams]
    const components = [...this.closedTeams]
    const order = compositionPolicy<{ teams: number[]; sessions: boolean; providers: number[] }>('runtimeCloseOrder', {
      teams: teams.length, sessions: sessionLifecycles.size, providers: this.#providersOwned.length,
    })
    for (const index of order.teams) components.push(await teams[index]!.closeForRuntime(deadlineAt))
    if (order.sessions) {
      const pending = sessionLifecycles.close()
      await atDeadline(resources, deadlineAt, () => pending).catch(() => undefined)
    }
    for (const index of order.providers) {
      const expired = compositionPolicy<boolean>('runtimeCloseExpired', [now(), deadlineAt])
      components.push(expired ? timedOutProvider(index) : this.#providersOwned[index]!.close({ at: deadlineAt, now }))
    }
    const until = observation.observationDeadline(deadlineAt)
    await observation.flushUntil(until)
    observation.seal()
    components.push(...await this.#exporters.close(until))
    operations.finishClose()
    return Object.freeze({
      state: 'closed', ...drained,
      components: Object.freeze(components), observationHealth: observation.health(),
    })
  }

  private retireTeam(registration: RuntimeTeamRegistration): void {
    const index = this.teams.indexOf(registration)
    if (index < 0) return
    this.teams.splice(index, 1)
    this.closedTeams.push(Object.freeze({ kind: 'agent-team', id: registration.id, status: 'closed' }))
    if (compositionPolicy<boolean>('retireTeam', this.closedTeams.length)) this.closedTeams.shift()
  }
}

/** Web preflight and whole-input identity validation both precede runtime-owned allocations. */
export async function startOwner(
  input: RuntimeOwnerOptions,
  host: typeof globalThis,
): Promise<RuntimeCompositionOwner> {
  const platform = createRuntimePlatform(host)
  const { options, plan, catalog } = prepareOwner(input)
  const resources = new RuntimeResources(platform)
  let observation: RuntimeObservationPort | undefined
  try {
    const resource = createRuntimeResource(options.resource, platform)
    observation = new RuntimeObservationPort(resource, plan.exporters, { platform, resources },
      observationOptions(options))
    const registry = new ModelRegistry({ observation, observationResource: resource,
      ...(options.defaults === undefined ? {} : { defaults: options.defaults }) })
    const capabilities = await activateRuntimeCapabilities(plan, {
      registry, logger: observation.logger({ scope: 'sdk.provider.setup' }), resources,
    }, {
        startupTimeoutMs: options.startupTimeoutMs, rollbackTimeoutMs: options.closeTimeoutMs,
        ...(options.signal === undefined ? {} : { signal: options.signal }),
      })
    return new RuntimeCompositionOwner({
      codeMode: options.experimentalCodeMode,
      registry, operations: new RuntimeOperations(resources), platform, resources, observation, resource,
      topology: catalog ? installedCatalog(catalog) : providerTopology(plan.selection),
      selection: plan.selection,
      providersOwned: capabilities.providers, exporters: capabilities.exporters,
      closeTimeoutMs: options.closeTimeoutMs, embeddingRegistry: capabilities.embeddingRegistry,
    })
  } catch (error) {
    observation?.seal()
    resources.close()
    throw error
  }
}

function timedOutProvider(index: number): RuntimeComponentCloseReport {
  return Object.freeze({ kind: 'provider-registration', id: `provider-${index}`, status: 'timed-out',
    error: Object.freeze({ code: 'CAPABILITY_CLEANUP_TIMEOUT', stage: 'provider-cleanup',
      message: 'Provider cleanup did not start before the runtime close deadline' }) })
}

function observationOptions(options: CapturedRuntimeOwnerOptions) {
  const config = options.observability
  return Object.fromEntries(Object.entries({
    mode: config.mode,
    content: config.content,
    minimumLogLevel: config.minimumLogLevel,
    processors: config.processors,
    redactors: config.redactors,
    includeErrorStacks: config.includeErrorStacks,
    openSpan: config.openSpan,
    maxEvents: config.maxQueueEvents,
    maxBytes: config.maxQueueBytes,
    maxBatchEvents: config.maxBatchEvents,
    maxBatchBytes: config.maxBatchBytes,
    flushTimeoutMs: config.flushTimeoutMs,
    shutdownTimeoutMs: config.shutdownTimeoutMs,
    diagnosticMaxEvents: options.diagnosticMaxEvents,
    diagnosticMaxBytes: options.diagnosticMaxBytes,
  }).filter(([, value]) => value !== undefined)) as ConstructorParameters<typeof RuntimeObservationPort>[3]
}
