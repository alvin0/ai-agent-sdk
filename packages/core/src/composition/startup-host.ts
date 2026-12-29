import { compositionPolicy } from '../internal/rust-host/composition.ts'
import { timeoutValue } from '../platform/config.ts'
import { AgentRuntimeConstructionError, checkPreflightAbort, type ConstructionFailure } from './common/errors.ts'
import { RuntimeExporters } from './exporter/lifecycle.ts'
import { activateRuntimeProviders } from './embedding/activation.ts'
import { EmbeddingRegistry } from './embedding/registry.ts'
import type { RuntimeCapabilityPlan } from './preflight.ts'
import type { ActivatedRuntimeCapabilities, CapabilityStartupOptions } from './startup.ts'
import type { ProviderRegistration } from './provider/activation.ts'
import type { SdkLogger } from '../logging/types.ts'
import type { ModelRegistry } from '../runtime/registry.ts'
import type { RuntimeResources } from '../platform/resources.ts'

type Dependencies = { registry: ModelRegistry; logger: SdkLogger; resources: RuntimeResources }
type Failure = ConstructionFailure | null

function deadlines(resources: RuntimeResources, start: number, undo: number) {
  const now = () => resources.platform.monotonicNow()
  const startup = { at: now() + start, now }
  let at: number | undefined
  const rollback = () => ({ at: at ??= now() + undo, now })
  return { startup, rollback }
}

function failure(error: unknown) {
  if (!(error instanceof AgentRuntimeConstructionError)) {
    return compositionPolicy<ConstructionFailure>('startupFailure', null)
  }
  return error
}

/** Resolve the clock only after activation and readiness. All rollbacks share the same deadline. */
export async function startupHost(
  plan: RuntimeCapabilityPlan, dependencies: Dependencies, options: CapabilityStartupOptions,
): Promise<ActivatedRuntimeCapabilities> {
  const { registry, logger, resources } = dependencies
  const start = timeoutValue(options.startupTimeoutMs)
  const undo = timeoutValue(options.rollbackTimeoutMs)
  const signal = options.signal
  checkPreflightAbort(signal)
  const timing = deadlines(resources, start, undo)
  const exporters = new RuntimeExporters(plan.exporters, resources)
  const embeddingRegistry = new EmbeddingRegistry()
  let providers: readonly ProviderRegistration[] = []
  let problem: Failure
  try {
    providers = activateRuntimeProviders({ registry, embeddingRegistry,
      providers: plan.providers, embeddingProviders: plan.embeddingProviders, logger,
      ...(signal === undefined ? {} : { signal }), deadlines: timing })
    await exporters.ready(timing.startup.at, signal)
    problem = null
  } catch (error) { problem = failure(error) }
  if (problem === null) {
    const aborted = signal?.aborted === true
    problem = compositionPolicy<Failure>('startupAdmission',
      [aborted, aborted ? null : timing.startup.now(), timing.startup.at])
  }
  if (problem === null) return Object.freeze({ providers, embeddingRegistry, exporters })
  const deadline = timing.rollback()
  const order = compositionPolicy<number[]>('startupRollback', providers.length)
  const cleanup = [...(problem.cleanup ?? [])]
  for (const index of order) cleanup.push(providers[index]!.close(deadline))
  cleanup.push(...await exporters.close(deadline.at))
  throw new AgentRuntimeConstructionError({ ...problem, cleanup })
}
