import type { ModelCatalogPolicy } from './types.ts'
import type { RuntimeProviderInfo } from '../provider/types.ts'

export type InstalledCatalog = { topology: RuntimeProviderInfo[]; policy: Required<ModelCatalogPolicy> }

const defaults = new WeakMap<readonly RuntimeProviderInfo[], Required<ModelCatalogPolicy>>()

/** Only the exact topology issued by the provider plan carries validated defaults. */
export function installedCatalog({ topology, policy }: InstalledCatalog) {
  for (const row of topology) {
    if (row.defaultModel) Object.freeze(row.defaultModel)
    Object.freeze(row)
  }
  defaults.set(topology, Object.freeze(policy))
  return Object.freeze(topology)
}

export function installedPolicy(topology: readonly RuntimeProviderInfo[]) {
  return defaults.get(topology)
}
