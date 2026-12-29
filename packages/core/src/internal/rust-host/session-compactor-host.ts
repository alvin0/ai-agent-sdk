import type { ContextCompactorOptions } from "../../agent/memory/compaction.ts"
import { createCompactionHost, type CompactionHost } from "./compaction-host.ts"

export type { CompactionHost }

/** Keep the live suppliers. The engine allocates its cooldown state with the first maintenance operation. */
export function compactionHost(input: ContextCompactorOptions, owner: object): CompactionHost {
  let current: CompactionHost | undefined
  const host = () => current ??= createCompactionHost(input, owner)
  return {
    beforeStep: context => host().beforeStep(context),
    onRequestError: context => host().onRequestError(context),
    compactNow: signal => host().compactNow(signal),
  }
}
