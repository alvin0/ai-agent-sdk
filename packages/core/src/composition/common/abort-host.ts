import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { AgentRuntimeConstructionError, ConstructionFailure } from './errors.ts'

export function checkStartupSignal(Failure: typeof AgentRuntimeConstructionError, signal?: AbortSignal) {
  if (signal?.aborted) throw new Failure(compositionPolicy<ConstructionFailure>('preflightFailure', { aborted: true }))
}
