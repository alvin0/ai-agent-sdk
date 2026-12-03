import { getPersistentRustRuntime, type CatalogCache } from '../../internal/rust-runtime/index.ts'
import type { ModelCatalogPolicy } from './types.ts'

export const cacheActions = { refresh: 0, good: 1, latest: 2 } as const

class CompatibilityCatalogCache implements CatalogCache {
  private revision = 0
  private retryAt = 0
  private nextDelay: number
  private expires: number | undefined
  private permanent = false

  constructor(private readonly policy: Required<ModelCatalogPolicy>) {
    this.nextDelay = policy.failureRetryMs
  }

  reuse(now: number, force: boolean): number {
    if (this.permanent) return cacheActions.good
    if (!force && this.expires !== undefined && now < this.expires) return cacheActions.good
    if (!force && now < this.retryAt) return cacheActions.latest
    return cacheActions.refresh
  }

  beginSuccess(now: number): number {
    this.nextDelay = this.policy.failureRetryMs
    this.retryAt = 0
    return now + this.policy.freshTtlMs
  }

  commitSuccess(permanent: boolean, expires: number): void {
    this.permanent = permanent
    this.expires = expires
  }

  beginFailure(now: number): number {
    this.retryAt = now + this.nextDelay
    this.nextDelay = Math.min(this.nextDelay * 2, this.policy.maxFailureRetryMs)
    return this.retryAt
  }

  canServeStale(now: number): boolean {
    return this.permanent || (this.expires !== undefined && now <= this.expires + this.policy.staleTtlMs)
  }

  nextRevision(): number { return ++this.revision }
}

export function catalogCache(policy: Required<ModelCatalogPolicy>): CatalogCache {
  const runtime = getPersistentRustRuntime()
  if (runtime === undefined) return new CompatibilityCatalogCache(policy)
  return new runtime.CatalogCache(policy.freshTtlMs, policy.staleTtlMs, policy.failureRetryMs, policy.maxFailureRetryMs)
}
