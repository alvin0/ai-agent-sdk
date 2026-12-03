import type { ModelCatalogSnapshot } from '../../contract/model-info.ts'
import { AgentSdkError } from '../../errors/agent-sdk-error.ts'
import { deepFreeze } from '../../primitives/freeze.ts'
import type { ModelRegistry } from '../../runtime/registry.ts'
import type { RuntimeResources } from '../../platform/resources.ts'
import { NOT_APPLICABLE_USAGE_COVERAGE } from '../../support-safe/error.ts'
import type { RuntimeOperations } from '../lifecycle/operations.ts'
import type { RuntimeProviderInfo } from '../provider/types.ts'
import { MODEL_CATALOG_ERROR_CODES } from './config.ts'
import { captureCatalogOptions, captureCatalogRoute, resolveCatalogPolicy } from './options.ts'
import { cacheActions, catalogCache } from './cache-policy.ts'
import type { CatalogCache } from '../../internal/rust-runtime/index.ts'
import type {
  CatalogGeneration, ModelCatalogPolicy, RuntimeModelCatalogSnapshot,
} from './types.ts'

interface CacheEntry {
  readonly cache: CatalogCache
  lastGood?: RuntimeModelCatalogSnapshot
  latest?: RuntimeModelCatalogSnapshot
  flight: CatalogFlight | undefined
}

interface CatalogFlight {
  readonly controller: AbortController
  readonly task: Promise<RuntimeModelCatalogSnapshot>
  waiters: number
  settled: boolean
}

interface CatalogDependencies {
  readonly registry: ModelRegistry
  readonly operations: RuntimeOperations
  readonly resources: RuntimeResources
}

/** Runtime-owned dynamic catalog cache with per-waiter cancellation. */
export class RuntimeModelCatalog {
  private readonly entries = new Map<string, CacheEntry>()
  private readonly policy: Required<ModelCatalogPolicy>

  private readonly registry: ModelRegistry
  private readonly operations: RuntimeOperations
  private readonly resources: RuntimeResources

  constructor(
    dependencies: CatalogDependencies,
    private readonly topology: readonly RuntimeProviderInfo[],
    policy?: ModelCatalogPolicy,
  ) {
    this.registry = dependencies.registry
    this.operations = dependencies.operations
    this.resources = dependencies.resources
    this.policy = resolveCatalogPolicy(policy)
  }

  get(routeValue: unknown, optionsValue?: unknown): Promise<RuntimeModelCatalogSnapshot> {
    const route = captureCatalogRoute(routeValue)
    const options = captureCatalogOptions(optionsValue)
    const provider = this.topology.find(row => row.route === route)
    if (provider === undefined) return Promise.reject(new AgentSdkError(
      'Model catalog route is unavailable', MODEL_CATALOG_ERROR_CODES.routeUnavailable,
    ))
    if (options.signal?.aborted) return Promise.reject(cancelled())
    const key = `${provider.pluginId}\u0000${provider.route}`
    const entry = this.entries.get(key) ?? this.createEntry(key)
    const active = entry.flight
    if (active !== undefined) return this.join(active, options.signal)
    const now = this.resources.platform.wallNow()
    const action = entry.cache.reuse(now, options.refresh === 'force')
    if (action === cacheActions.good && entry.lastGood !== undefined) return Promise.resolve(entry.lastGood)
    if (action === cacheActions.latest && entry.latest !== undefined) return Promise.resolve(entry.latest)
    const flight = this.start(entry, provider)
    return this.join(flight, options.signal)
  }

  private createEntry(key: string): CacheEntry {
    const entry: CacheEntry = { cache: catalogCache(this.policy), flight: undefined }
    this.entries.set(key, entry)
    return entry
  }

  private start(entry: CacheEntry, provider: RuntimeProviderInfo): CatalogFlight {
    const controller = this.resources.platform.controller()
    const flight = { controller, waiters: 0, settled: false } as CatalogFlight
    const task = this.operations.execute('model-catalog', { signal: controller.signal }, async lease => {
      try {
        const source = await this.registry.modelCatalog(provider.route, { signal: lease.signal, refresh: 'force' })
        if (lease.signal.aborted) throw cancelled()
        const generation = successfulGeneration(source)
        const now = this.resources.platform.wallNow()
        let published!: RuntimeModelCatalogSnapshot
        if (!lease.publish(() => { published = this.publishSuccess(entry, provider, generation,
          now) })) throw cancelled()
        return published
      } catch (error) {
        if (lease.signal.aborted) throw cancelled()
        const now = this.resources.platform.wallNow()
        let published!: RuntimeModelCatalogSnapshot
        if (!lease.publish(() => { published = this.publishFailure(entry, provider, now) })) throw cancelled()
        void error
        return published
      }
    })
    Object.defineProperty(flight, 'task', { value: task, enumerable: true })
    entry.flight = flight
    void task.finally(() => {
      flight.settled = true
      if (entry.flight === flight) entry.flight = undefined
    }).catch(() => undefined)
    void task.catch(() => undefined)
    return flight
  }

  private join(flight: CatalogFlight, signal?: AbortSignal): Promise<RuntimeModelCatalogSnapshot> {
    flight.waiters++
    return new Promise((resolve, reject) => {
      let done = false
      let release = (): void => undefined
      const finish = (action: () => void): void => {
        if (done) return
        done = true
        release()
        flight.waiters--
        if (flight.waiters === 0 && !flight.settled) flight.controller.abort()
        action()
      }
      if (signal !== undefined) release = this.resources.onAbort(signal, () => finish(() => reject(cancelled())))
      flight.task.then(value => finish(() => resolve(value)), error => finish(() => reject(error)))
    })
  }

  private publishSuccess(
    entry: CacheEntry, provider: RuntimeProviderInfo, source: CatalogGeneration, now: number,
  ): RuntimeModelCatalogSnapshot {
    const expiresMs = entry.cache.beginSuccess(now)
    const staticCatalog = source.state === 'static'
    const snapshot = deepFreeze({ provider, state: source.state, revision: revision(entry),
      models: source.models, observedAt: iso(now),
      ...(staticCatalog ? {} : { expiresAt: iso(expiresMs) }) })
    entry.cache.commitSuccess(staticCatalog, expiresMs)
    entry.lastGood = snapshot
    entry.latest = snapshot
    return snapshot
  }

  private publishFailure(
    entry: CacheEntry, provider: RuntimeProviderInfo, now: number,
  ): RuntimeModelCatalogSnapshot {
    const retryAt = entry.cache.beginFailure(now)
    const good = entry.lastGood
    const usable = entry.cache.canServeStale(now) && good !== undefined
    const error = deepFreeze({ code: MODEL_CATALOG_ERROR_CODES.refreshUnavailable,
      stage: 'model-catalog', message: 'Model catalog refresh did not complete',
      usageCoverage: NOT_APPLICABLE_USAGE_COVERAGE, possiblyBilledAttemptsWithoutUsage: 0 })
    const snapshot: RuntimeModelCatalogSnapshot = deepFreeze({
      provider, state: usable ? 'stale' as const : 'unavailable' as const, revision: revision(entry),
      models: usable ? good.models : [], observedAt: iso(now), retryAt: iso(retryAt), error })
    entry.latest = snapshot
    return snapshot
  }
}

function successfulGeneration(source: ModelCatalogSnapshot): CatalogGeneration {
  if (source.state !== 'static' && source.state !== 'fresh' && source.state !== 'empty') {
    throw new AgentSdkError('Adapter catalog is unavailable', MODEL_CATALOG_ERROR_CODES.refreshUnavailable)
  }
  return Object.freeze({ state: source.state, models: deepFreeze(structuredClone(source.models)) })
}

function revision(entry: CacheEntry): string { return `catalog-${entry.cache.nextRevision()}` }
function iso(value: number): string { return new Date(value).toISOString() }
function cancelled(): AgentSdkError {
  return new AgentSdkError('Model catalog request was cancelled', 'RUNTIME_OPERATION_ABORTED')
}
